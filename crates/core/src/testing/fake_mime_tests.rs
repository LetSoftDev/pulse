//! Tests of the fake codec.

use super::*;
use crate::model::{Composition, OutgoingAttachment};
use crate::testing::fixtures::{OWNER, mailbox};

#[tokio::test]
async fn decode_part_passes_plain_bodies_and_refuses_encoded_ones() {
    for encoding in ["7bit", "8bit", "binary", "x-unknown"] {
        let body = FakeMimeCodec
            .decode_part(b"%PDF".to_vec(), encoding.into())
            .await
            .unwrap();
        assert_eq!(body, b"%PDF");
    }
    for encoding in ["base64", "Quoted-Printable"] {
        let refused = FakeMimeCodec
            .decode_part(b"JVBERg==".to_vec(), encoding.into())
            .await;
        assert!(
            matches!(refused, Err(CoreError::Protocol(_))),
            "{refused:?}"
        );
    }
}

#[tokio::test]
async fn build_and_parse_round_trip() {
    let message = OutgoingMessage {
        reaction: None,
        message_id: "out-1@pulse.example".into(),
        from: mailbox(OWNER, None),
        to: vec![mailbox("anna@pulse.example", None)],
        cc: Vec::new(),
        bcc: Vec::new(),
        date: Timestamp::from_millis(7),
        subject: Some("Hi".into()),
        body_text: "Hello Anna".into(),
        composition: Composition::New,
        attachments: vec![OutgoingAttachment {
            file_name: "plan.txt".into(),
            mime_type: "text/plain".into(),
            content: b"abc".to_vec(),
        }],
        key: None,
        signature: None,
    };
    let raw = FakeMimeCodec.build(message).await.unwrap();
    let parsed = FakeMimeCodec
        .parse(raw.clone(), Timestamp::from_millis(0))
        .await
        .unwrap();
    assert_eq!(parsed.message_id.as_deref(), Some("out-1@pulse.example"));
    assert_eq!(parsed.body_text, "Hello Anna");
    assert_eq!(parsed.date, Timestamp::from_millis(7));
    assert_eq!(parsed.attachments[0].part_path, "2");
    let content = FakeMimeCodec
        .attachment_content(raw, "2".into())
        .await
        .unwrap();
    assert_eq!(content, b"abc");
}

#[tokio::test]
async fn clean_html_escapes_the_html() {
    for images in [RemoteImages::Blocked, RemoteImages::Allowed] {
        let clean = FakeMimeCodec
            .clean_html(
                "<b class='x'>Tom & \"Anna\"</b>".into(),
                images,
                EmbeddedImages::default(),
            )
            .await
            .unwrap();
        assert_eq!(
            clean.html(),
            "&lt;b class=&#39;x&#39;&gt;Tom &amp; &quot;Anna&quot;&lt;/b&gt;"
        );
        assert_eq!(clean.remote_images_removed(), 0);
    }
}

#[tokio::test]
async fn clean_html_counts_images_only_when_blocked() {
    let html = "<img src='https://a.example/1.png'><img src='x'>";
    let blocked = FakeMimeCodec
        .clean_html(
            html.into(),
            RemoteImages::Blocked,
            EmbeddedImages::default(),
        )
        .await
        .unwrap();
    let allowed = FakeMimeCodec
        .clean_html(
            html.into(),
            RemoteImages::Allowed,
            EmbeddedImages::default(),
        )
        .await
        .unwrap();
    assert_eq!(blocked.remote_images_removed(), 2);
    assert_eq!(allowed.remote_images_removed(), 0);
    assert_eq!(blocked.html(), allowed.html());
}

#[tokio::test]
async fn unreadable_and_senderless_mail_is_refused() {
    let mut raw = FakeMimeCodec::mail("x@pulse.example", "anna@pulse.example", &[OWNER], 1);
    raw.splice(0..0, b"Unreadable: yes\r\n".iter().copied());
    for raw in [raw, b"Subject: x\r\n\r\n".to_vec()] {
        assert!(matches!(
            FakeMimeCodec.parse(raw, Timestamp::from_millis(0)).await,
            Err(CoreError::Protocol(_))
        ));
    }
}

#[tokio::test]
async fn unsubscribe_headers_are_read_from_a_header_alone() {
    let link = "https://news.example/u";
    let raw = format!("List-Unsubscribe: {link}\r\nList-Unsubscribe-Post: yes\r\n\r\n");
    let found = FakeMimeCodec.unsubscribe_headers(raw.into()).await.unwrap();
    assert_eq!(
        found,
        Some(UnsubscribeHeaders {
            links: vec![link.into()],
            one_click: true
        })
    );
    let none = FakeMimeCodec.unsubscribe_headers(b"Subject: x\r\n\r\n".to_vec());
    assert_eq!(none.await.unwrap(), None);
}
