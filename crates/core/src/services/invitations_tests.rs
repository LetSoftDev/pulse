//! Tests of [`AttachmentService::invitations`].

use super::tests::service;
use super::*;
use crate::ports::MessageRepo;
use crate::testing::meeting;
use crate::testing::server_fixture::{ServerFixture, with_file, with_invitation};

/// A message with these files, each with its type.
fn with_files(message_id: &str, files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut head = format!("From: anna@pulse.example\r\nMessage-ID: <{message_id}>\r\n");
    for (mime_type, content) in files {
        let hex: String = content.iter().map(|b| format!("{b:02x}")).collect();
        head.push_str(&format!("Attachment: {mime_type} {hex} file\r\n"));
    }
    head.push_str("\r\nCome");
    head.into_bytes()
}

#[tokio::test]
async fn the_invitations_of_a_message_come_from_one_fetch_without_a_word() {
    let f = ServerFixture::new().await;
    let plan = meeting("m1", 0, "Plan");
    let raw = with_files(
        "i1@pulse.example",
        &[
            ("text/calendar", &plan),
            ("application/ics", &plan),
            ("text/calendar", b"BEGIN:VCARD"),
            ("application/pdf", &plan),
        ],
    );
    let message = f.arrive(&raw).await;
    let files = f.store.message(message).await.unwrap().attachments;
    let mut events = f.events.subscribe();
    let service = service(&f);
    let runs = f.sessions.runs();

    let found = service.invitations(message).await.unwrap();

    assert_eq!(found.len(), 2, "no meeting in one, the other is a PDF");
    assert_eq!(found[&files[0].id].title.as_deref(), Some("Plan"));
    assert!(found[&files[0].id] == found[&files[1].id]);
    assert_eq!(f.sessions.runs(), runs + 1);
    assert_eq!(events.try_recv(), None, "nobody asked for a download");

    f.server.set_offline(true);
    assert!(service.invitations(message).await.unwrap() == found);
}

#[tokio::test]
async fn an_invitation_is_asked_for_again_only_if_that_may_help() {
    let f = ServerFixture::new().await;
    let raw = with_invitation("i1@pulse.example", &meeting("m1", 0, "Plan"));
    let message = f.arrive(&raw).await;
    let service = service(&f);
    f.server.set_offline(true);
    let offline = service.invitations(message).await;
    assert!(matches!(offline, Err(CoreError::Network(_))), "{offline:?}");
    f.server.set_offline(false);

    let at = f.store.message_locations(message).await.unwrap()[0].clone();
    f.server.expunge(f.account.login_name(), &at.folder, at.uid);
    assert!(service.invitations(message).await.unwrap().is_empty());
}

#[tokio::test]
async fn other_files_are_not_downloaded_for_it() {
    let f = ServerFixture::new().await;
    let pdf = f.arrive(&with_file("f1@pulse.example", b"%PDF")).await;
    let runs = f.sessions.runs();
    let found = service(&f).invitations(pdf).await.unwrap();
    assert!(found.is_empty());
    assert_eq!(f.sessions.runs(), runs);
}

#[tokio::test]
async fn a_message_full_of_calendar_files_is_not_read_to_its_end() {
    let f = ServerFixture::new().await;
    let plan = meeting("m1", 0, "Plan");
    let files = vec![("text/calendar", plan.as_slice()); MAX_INVITATIONS + 5];
    let message = f.arrive(&with_files("i1@pulse.example", &files)).await;
    let found = service(&f).invitations(message).await.unwrap();
    assert_eq!(found.len(), MAX_INVITATIONS);
}
