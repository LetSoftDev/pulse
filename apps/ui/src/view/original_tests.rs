use pulse_core::CoreError;
use pulse_core::model::{CleanHtml, RemoteImages};
use pulse_core::views::OriginalView;

use pulse_core::EmailAddress;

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
    assert!(CSP_ALLOWED.contains("img-src data: https:; upgrade-insecure-requests;"));
    assert!(!CSP_ALLOWED.contains("http:"));
    assert_eq!(
        allowed,
        blocked.replace(
            "img-src data:",
            "img-src data: https:; upgrade-insecure-requests"
        )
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
    let screen = original_screen(
        &Ok(view.clone()),
        RemoteImages::Blocked,
        None,
        Pictures::NotAsked,
        &EN,
    );
    assert!(screen.document.is_some());
    assert_eq!(
        screen.document,
        frame_document(&view, RemoteImages::Blocked)
    );
    assert!(matches!(
        screen.remote,
        Some(RemoteNote::Blocked { count: 3, .. })
    ));
    assert_eq!(screen.note, None);
}

#[test]
fn an_omitted_or_too_complex_original_offers_save_original() {
    let omitted = original_screen(
        &Ok(OriginalView::Omitted),
        RemoteImages::Blocked,
        None,
        Pictures::NotAsked,
        &EN,
    );
    assert_eq!(omitted.document, None);
    assert_eq!(omitted.note.as_deref(), Some(EN.original_too_large));
    let complex = Err(CoreError::Validation("too complex".into()));
    let complex = original_screen(
        &complex,
        RemoteImages::Blocked,
        None,
        Pictures::NotAsked,
        &EN,
    );
    assert_eq!(complex.document, None);
    assert_eq!(complex.note.as_deref(), Some(EN.original_too_complex));
}

#[test]
fn other_errors_say_what_went_wrong() {
    let gone = Err(CoreError::NotFound("message".into()));
    let screen = original_screen(&gone, RemoteImages::Blocked, None, Pictures::NotAsked, &EN);
    assert_eq!(screen.document, None);
    assert_eq!(
        screen.note.as_deref(),
        Some(crate::i18n::error_text(&EN, &CoreError::NotFound("message".into())).headline)
    );
}

#[test]
fn the_line_about_pictures_follows_their_fetch() {
    let missing = |n| {
        Ok(OriginalView::Html(
            CleanHtml::new("<p>Hi</p>".into(), 0).with_embedded_missing(n),
        ))
    };
    let line = |n, pictures| {
        original_screen(&missing(n), RemoteImages::Blocked, None, pictures, &EN).pictures
    };

    assert_eq!(line(0, Pictures::Loaded), None);
    assert_eq!(
        line(2, Pictures::Loading).unwrap().text,
        EN.pictures_loading
    );
    let failed = line(2, Pictures::Failed).unwrap();
    assert_eq!(
        (failed.text.as_str(), failed.retry),
        (EN.pictures_failed, true)
    );
    let left = line(2, Pictures::Loaded).unwrap();
    assert_eq!((left.text, left.retry), ((EN.pictures_missing)(2), false));
}

/// Each state of the remote images offers what is left to choose.
#[test]
fn the_remote_line_follows_the_choice_for_the_sender() {
    let html = |removed| {
        Ok(OriginalView::Html(CleanHtml::new(
            "<p>Hi</p>".into(),
            removed,
        )))
    };
    let choice = |images| SenderImages {
        sender: EmailAddress::parse("news@shop.example").unwrap(),
        images,
    };
    let line = |removed, images, sender: Option<&SenderImages>| {
        original_screen(&html(removed), images, sender, Pictures::NotAsked, &EN).remote
    };
    let sender = || "news@shop.example".to_owned();
    let (ask, always) = (choice(RemoteImages::Blocked), choice(RemoteImages::Allowed));

    let blocked = line(2, RemoteImages::Blocked, Some(&ask));
    let expected = RemoteNote::Blocked {
        count: 2,
        trackers: 0,
        sender: Some(sender()),
    };
    assert!(blocked == Some(expected));
    let own = line(2, RemoteImages::Blocked, None);
    let expected = RemoteNote::Blocked {
        count: 2,
        trackers: 0,
        sender: None,
    };
    assert!(own == Some(expected));
    assert!(line(0, RemoteImages::Blocked, Some(&ask)).is_none());
    let loaded = line(0, RemoteImages::Allowed, Some(&ask));
    let expected = RemoteNote::Loaded {
        trackers: 0,
        sender: sender(),
    };
    assert!(loaded == Some(expected));
    let remembered = line(0, RemoteImages::Allowed, Some(&always));
    let expected = RemoteNote::Remembered {
        trackers: 0,
        sender: sender(),
    };
    assert!(remembered == Some(expected));
    assert!(line(0, RemoteImages::Allowed, None).is_none());
}

/// Trackers are counted among what is not shown, and nothing offers to load
/// them.
#[test]
fn trackers_are_counted_and_never_offered() {
    let choice = SenderImages {
        sender: EmailAddress::parse("news@shop.example").unwrap(),
        images: RemoteImages::Blocked,
    };
    let line = |removed, trackers, images, sender| {
        let clean = CleanHtml::new("<p>Hi</p>".into(), removed).with_trackers_removed(trackers);
        let view = Ok(OriginalView::Html(clean));
        original_screen(&view, images, sender, Pictures::NotAsked, &EN).remote
    };
    let some = line(9, 3, RemoteImages::Blocked, None);
    let expected = RemoteNote::Blocked {
        count: 12,
        trackers: 3,
        sender: None,
    };
    assert!(some == Some(expected));
    let only = || Some(RemoteNote::Trackers { count: 3 });
    assert!(line(0, 3, RemoteImages::Blocked, Some(&choice)) == only());
    assert!(line(0, 3, RemoteImages::Allowed, None) == only());
    let loaded = line(0, 3, RemoteImages::Allowed, Some(&choice));
    assert!(matches!(
        loaded,
        Some(RemoteNote::Loaded { trackers: 3, .. })
    ));
}
