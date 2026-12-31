//! File cards: their buttons and states, and which files offer *Open*.

use dioxus::prelude::*;
use jiff::tz::TimeZone;
use pulse_core::model::{Attachment, AttachmentMeta};
use pulse_core::{AttachmentId, Timestamp};

use super::tests::{bubble, render};
use super::*;
use crate::i18n::EN;
use crate::view::photos::{PhotoState, PhotoView};
use crate::view::test_support::message;
use crate::view::timeline::{BubbleView, FileView, TimelineItem, build};

#[test]
fn file_card_download_button_names_the_file() {
    let html = render(|| {
        let mut with_file = bubble(false);
        with_file.files.push(FileView {
            id: AttachmentId::new(),
            name: "Contract.pdf".into(),
            size: "1.1 MB".into(),
            badge: "PDF".into(),
            opens: true,
            photo: PhotoState::None,
            upload: None,
        });
        rsx! {
            Bubble { bubble: with_file, onreply: |()| {}, onforward: |()| {}, onshow_original: |()| {}, onprint: |()| {}, onsave_original: |()| {}, onblock: |_| {}, ondelete: |()| {}, ondecrypt: |()| {}, onfile: |_| {}, onretry: |_| {}, onedit: |_| {}, onconfirm: |_| {} }
        }
    });
    assert!(
        html.contains(r#"aria-label="Download Contract.pdf""#),
        "{html}"
    );
    assert!(html.contains("1.1 MB"), "{html}");
}

#[test]
fn a_command_attachment_shows_no_open() {
    let html = render(|| {
        let mut view = message("f@x.example", Timestamp::from_millis(0), false);
        for name in ["run.command", "Contract.pdf"] {
            view.message.attachments.push(Attachment::from_meta(
                AttachmentMeta {
                    part_path: "2".into(),
                    file_name: name.into(),
                    mime_type: "application/octet-stream".into(),
                    size: 1_024,
                },
                view.message.id,
            ));
        }
        let items = build(
            &[view],
            None,
            Timestamp::from_millis(0),
            &TimeZone::UTC,
            &EN,
        );
        let Some(TimelineItem::Message(bubble)) = items.into_iter().last() else {
            return rsx! {};
        };
        rsx! {
            Bubble { bubble: *bubble, onreply: |()| {}, onforward: |()| {}, onshow_original: |()| {}, onprint: |()| {}, onsave_original: |()| {}, onblock: |_| {}, ondelete: |()| {}, ondecrypt: |()| {}, onfile: |_| {}, onretry: |_| {}, onedit: |_| {}, onconfirm: |_| {} }
        }
    });
    assert!(
        html.contains(r#"aria-label="Download run.command""#),
        "{html}"
    );
    assert!(!html.contains("Open run.command"), "{html}");
    assert!(html.contains(r#"aria-label="Open Contract.pdf""#), "{html}");
}

#[test]
fn a_saved_file_says_so() {
    let html = render(|| {
        rsx! {
            FileCard {
                name: "Contract.pdf",
                size: "1.1 MB",
                badge: "PDF",
                state: FileState::Saved,
                action: FileAction::Download,
                onaction: |()| {},
            }
        }
    });
    assert!(html.contains(">Saved<"), "{html}");
    assert!(html.contains(r#"role="status""#), "{html}");
}

fn with_files(count: usize) -> BubbleView {
    BubbleView {
        files: (1..=count)
            .map(|n| FileView {
                id: pulse_core::AttachmentId::new(),
                name: format!("paper-{n}.pdf"),
                size: "1 KB".into(),
                badge: "PDF".into(),
                opens: true,
                photo: PhotoState::None,
                upload: None,
            })
            .collect(),
        ..bubble(false)
    }
}

/// Many files fold to the first two; three still show whole (P13).
#[test]
fn many_files_fold() {
    let many = render(
        || rsx! { Bubble { bubble: with_files(7), onreply: |()| {}, onforward: |()| {}, onshow_original: |()| {}, onprint: |()| {}, onsave_original: |()| {}, onblock: |_| {}, ondelete: |()| {}, ondecrypt: |()| {}, onfile: |_| {}, onretry: |_| {}, onedit: |_| {}, onconfirm: |_| {} } },
    );
    assert!(many.contains("paper-2.pdf"), "{many}");
    assert!(!many.contains("paper-3.pdf"), "{many}");
    assert!(many.contains("Show 5 more files"), "{many}");

    let few = render(
        || rsx! { Bubble { bubble: with_files(3), onreply: |()| {}, onforward: |()| {}, onshow_original: |()| {}, onprint: |()| {}, onsave_original: |()| {}, onblock: |_| {}, ondelete: |()| {}, ondecrypt: |()| {}, onfile: |_| {}, onretry: |_| {}, onedit: |_| {}, onconfirm: |_| {} } },
    );
    assert!(few.contains("paper-3.pdf"), "{few}");
    assert!(!few.contains("more file"), "{few}");
}

fn with_photos(count: usize, also_a_paper: bool) -> BubbleView {
    let mut view = with_files(count);
    for file in &mut view.files {
        file.photo = PhotoState::Ready(PhotoView {
            src: "data:image/jpeg;base64,AAAA".into(),
            width: 800,
            height: 600,
        });
    }
    if also_a_paper {
        view.files.extend(with_files(1).files);
    }
    view
}

/// Photos alone are pictures; next to a paper they are cards with the
/// picture in place of the badge (P13).
#[test]
fn photos_alone_are_a_grid_and_with_other_files_cards() {
    let html = render(
        || rsx! { Bubble { bubble: with_photos(2, false), onreply: |()| {}, onforward: |()| {}, onshow_original: |()| {}, onprint: |()| {}, onsave_original: |()| {}, onblock: |_| {}, ondelete: |()| {}, ondecrypt: |()| {}, onfile: |_| {}, onretry: |_| {}, onedit: |_| {}, onconfirm: |_| {} } },
    );
    assert_eq!(html.matches("class=\"photo\"").count(), 2, "{html}");
    assert!(!html.contains("file-card"), "{html}");

    let html = render(
        || rsx! { Bubble { bubble: with_photos(1, true), onreply: |()| {}, onforward: |()| {}, onshow_original: |()| {}, onprint: |()| {}, onsave_original: |()| {}, onblock: |_| {}, ondelete: |()| {}, ondecrypt: |()| {}, onfile: |_| {}, onretry: |_| {}, onedit: |_| {}, onconfirm: |_| {} } },
    );
    assert_eq!(html.matches("file-card").count(), 2, "{html}");
    assert_eq!(html.matches("<img").count(), 1, "{html}");
}

#[test]
fn more_than_four_photos_fold() {
    let html = render(
        || rsx! { Bubble { bubble: with_photos(6, false), onreply: |()| {}, onforward: |()| {}, onshow_original: |()| {}, onprint: |()| {}, onsave_original: |()| {}, onblock: |_| {}, ondelete: |()| {}, ondecrypt: |()| {}, onfile: |_| {}, onretry: |_| {}, onedit: |_| {}, onconfirm: |_| {} } },
    );
    assert_eq!(html.matches("<img").count(), 4, "{html}");
    assert!(html.contains("Show 2 more files"), "{html}");
}
