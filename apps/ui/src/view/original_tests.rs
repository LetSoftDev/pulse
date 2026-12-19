use pulse_core::CoreError;
use pulse_core::model::{CleanHtml, RemoteImages};
use pulse_core::views::OriginalView;

use super::*;
use crate::i18n::EN;

fn html(body: &str) -> OriginalView {
    OriginalView::Html(CleanHtml::new(body.to_owned(), 0))
}

fn document(view: &OriginalView, images: RemoteImages) -> String {
    frame_document(view, images).unwrap_or_else(|| panic!("no document"))
}

/// The `content` of the document's Content-Security-Policy `meta`.
fn policy_of(document: &str) -> &str {
    document
        .split(r#"http-equiv="Content-Security-Policy" content=""#)
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .unwrap_or_else(|| panic!("no policy in {document}"))
}

#[test]
fn the_frame_document_blocks_everything_remote_by_default() {
    let document = document(&html("<p>Hi</p>"), RemoteImages::Blocked);
    let policy = policy_of(&document);
    assert_eq!(policy, CSP_BLOCKED);
    let directives: Vec<&str> = policy.split(';').map(str::trim).collect();
    assert!(directives.contains(&"default-src 'none'"), "{policy}");
    assert!(directives.contains(&"img-src data:"), "{policy}");
    assert!(
        directives.contains(&"style-src 'unsafe-inline'"),
        "{policy}"
    );
    // No script source: `default-src 'none'` applies to scripts.
    assert!(!policy.contains("script-src"), "{policy}");
    assert!(!policy.contains("http"), "{policy}");
    assert!(
        document.ends_with("<body><p>Hi</p></body></html>"),
        "{document}"
    );
}

#[test]
fn allowed_images_extend_img_src_only() {
    let blocked = document(&html("<p>Hi</p>"), RemoteImages::Blocked);
    let allowed = document(&html("<p>Hi</p>"), RemoteImages::Allowed);
    assert_eq!(policy_of(&allowed), CSP_ALLOWED);
    assert!(CSP_ALLOWED.contains("img-src data: http: https:;"));
    assert_eq!(
        allowed,
        blocked.replace("img-src data:", "img-src data: http: https:")
    );
    assert_eq!(csp(RemoteImages::Blocked), CSP_BLOCKED);
    assert_eq!(csp(RemoteImages::Allowed), CSP_ALLOWED);
}

#[test]
fn text_originals_are_escaped() {
    let view = OriginalView::Text("Tom & <b>Anna</b>\nsecond line".into());
    let document = document(&view, RemoteImages::Blocked);
    assert!(
        document.ends_with(
            "<body><pre style=\"white-space:pre-wrap;font:inherit;margin:0\">\
             Tom &amp; &lt;b&gt;Anna&lt;/b&gt;\nsecond line</pre></body></html>"
        ),
        "{document}"
    );
    assert!(!document.contains("<b>"), "{document}");
}

#[test]
fn the_frame_has_no_meta_refresh_or_base() {
    let document = document(&html("<p>Hi</p>"), RemoteImages::Blocked);
    let (head, _) = document
        .split_once("<body>")
        .unwrap_or_else(|| panic!("{document}"));
    assert_eq!(
        head,
        "<!doctype html><html><head><meta charset=\"utf-8\">\
         <meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; img-src data:; \
         style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'\">\
         <meta name=\"color-scheme\" content=\"light\"></head>"
    );
    assert_eq!(head.matches("<meta").count(), 3);
    assert!(
        !head.contains("refresh") && !head.contains("<base"),
        "{head}"
    );
}

#[test]
fn an_omitted_original_has_no_document() {
    assert_eq!(
        frame_document(&OriginalView::Omitted, RemoteImages::Blocked),
        None
    );
}

#[test]
fn the_screen_frames_html_and_counts_remote_images() {
    let view = OriginalView::Html(CleanHtml::new("<p>Hi</p>".into(), 3));
    let screen = original_screen(&Ok(view.clone()), RemoteImages::Blocked, &EN);
    assert!(screen.document.is_some());
    assert_eq!(
        screen.document,
        frame_document(&view, RemoteImages::Blocked)
    );
    assert_eq!(screen.remote_removed, 3);
    assert_eq!(screen.note, None);
}

#[test]
fn an_omitted_or_too_complex_original_offers_save_original() {
    let omitted = original_screen(&Ok(OriginalView::Omitted), RemoteImages::Blocked, &EN);
    assert_eq!(omitted.document, None);
    assert_eq!(omitted.note.as_deref(), Some(EN.original_too_large));
    let complex = Err(CoreError::Validation("too complex".into()));
    let complex = original_screen(&complex, RemoteImages::Blocked, &EN);
    assert_eq!(complex.document, None);
    assert_eq!(complex.note.as_deref(), Some(EN.original_too_complex));
}

#[test]
fn other_errors_say_what_went_wrong() {
    let gone = Err(CoreError::NotFound("message".into()));
    let screen = original_screen(&gone, RemoteImages::Blocked, &EN);
    assert_eq!(screen.document, None);
    assert_eq!(
        screen.note.as_deref(),
        Some(crate::i18n::error_text(&EN, &CoreError::NotFound("message".into())).headline)
    );
}
