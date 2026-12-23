//! Tests of [`InMemoryMailServer`](super::InMemoryMailServer) beyond the
//! transport contract.

use super::*;
use crate::model::{AuthMethod, SecretRef};
use crate::testing::contract::transport::{TRASH, TransportFixture, test_message};
use crate::testing::fixtures::account_at;

fn fixture() -> TransportFixture {
    let server = InMemoryMailServer::new();
    let password = |text: &str| Secret::from(text.to_owned());
    server.add_user("anna@pulse.example", &password("anna-pw"));
    server.add_user("ben@pulse.example", &password("ben-pw"));
    server.add_folder("anna@pulse.example", TRASH, Some(FolderRole::Trash));
    let mut sender = account_at("anna@pulse.example");
    sender.auth = AuthMethod::Password(SecretRef::for_account(sender.id));
    TransportFixture {
        transport: Arc::new(server),
        sender,
        sender_credentials: Credentials::Password(password("anna-pw")),
        recipient: account_at("ben@pulse.example"),
        recipient_credentials: Credentials::OAuth2 {
            access_token: password("ben-pw"),
        },
        wrong_credentials: Credentials::Password(password("nope")),
    }
}

crate::mail_transport_contract_tests!(fixture());

/// A failing test prints what it compares: sent mail shows its size,
/// never its addresses or bytes, even with synthetic data.
#[test]
fn sent_mail_debug_hides_the_message() {
    let sent = SentMail {
        envelope: Envelope::new(
            crate::testing::fixtures::addr("anna@pulse.example"),
            [crate::testing::fixtures::addr("ben@pulse.example")],
        )
        .unwrap(),
        mime: b"Subject: secret plans".to_vec(),
    };
    let shown = format!("{sent:?}");
    assert!(
        !shown.contains("secret") && !shown.contains("pulse.example"),
        "{shown}"
    );
    assert!(shown.contains("21"), "the size is shown: {shown}");
}

#[tokio::test]
async fn idle_reports_mail_from_another_session() {
    let fixture = fixture();
    let mut idler = fixture
        .transport
        .connect(&fixture.recipient, &fixture.recipient_credentials)
        .await
        .unwrap();
    let envelope = Envelope::new(
        fixture.sender.address.clone(),
        [fixture.recipient.address.clone()],
    )
    .unwrap();
    let (_, mime) = test_message(0);
    let wake = Notify::new();
    let status = idler.folder_status("INBOX").await.unwrap();
    let synced = crate::model::IdleBaseline {
        uidvalidity: status.uidvalidity,
        uid_next: status.uid_next,
    };
    let attempt = SendAttempt::new(mime.len() as u64);
    let (outcome, sent) = tokio::join!(
        idler.idle("INBOX", synced, std::time::Duration::from_secs(60), &wake),
        fixture.transport.send(
            &fixture.sender,
            &fixture.sender_credentials,
            &envelope,
            &mime,
            &attempt
        ),
    );
    assert_eq!(sent.unwrap(), SendOutcome::Accepted);
    assert_eq!(outcome.unwrap(), crate::model::IdleOutcome::Changed);
}

#[tokio::test]
async fn idle_times_out_after_max_wait() {
    let fixture = fixture();
    let mut session = fixture
        .transport
        .connect(&fixture.recipient, &fixture.recipient_credentials)
        .await
        .unwrap();
    let status = session.folder_status("INBOX").await.unwrap();
    let synced = crate::model::IdleBaseline {
        uidvalidity: status.uidvalidity,
        uid_next: status.uid_next,
    };
    let outcome = session
        .idle(
            "INBOX",
            synced,
            std::time::Duration::from_millis(20),
            &Notify::new(),
        )
        .await
        .unwrap();
    assert_eq!(outcome, crate::model::IdleOutcome::TimedOut);
}

#[tokio::test]
async fn scripted_failures_come_first() {
    let fixture = fixture();
    let server = InMemoryMailServer::new();
    server.add_user("anna@pulse.example", &Secret::from("anna-pw".to_owned()));
    server.fail_next_connection(CoreError::Network("down".into()));
    server.push_send_outcome(SendOutcome::Unknown("eof".into()));
    let first = server
        .connect(&fixture.sender, &fixture.sender_credentials)
        .await;
    assert!(matches!(first, Err(CoreError::Network(_))));
    let envelope = Envelope::new(
        fixture.sender.address.clone(),
        [fixture.recipient.address.clone()],
    )
    .unwrap();
    let outcome = server
        .send(
            &fixture.sender,
            &fixture.sender_credentials,
            &envelope,
            b"x",
            &SendAttempt::new(1),
        )
        .await
        .unwrap();
    assert_eq!(outcome, SendOutcome::Unknown("eof".into()));
    assert!(server.sent().is_empty());
}

/// A panic in the transport, as a bug in an adapter would cause, for the
/// workers' restart tests: once per call armed, then normal again.
#[tokio::test]
async fn armed_panics_fire_once() {
    let fixture = fixture();
    let server = InMemoryMailServer::new();
    server.add_user("anna@pulse.example", &Secret::from("anna-pw".to_owned()));
    let sender = fixture.sender.clone();
    let credentials = fixture.sender_credentials.clone();
    server.panic_next_connection();
    let connect = {
        let (server, sender, credentials) = (server.clone(), sender.clone(), credentials.clone());
        tokio::spawn(async move { server.connect(&sender, &credentials).await.map(|_| ()) })
    };
    assert!(connect.await.unwrap_err().is_panic());
    assert!(server.connect(&sender, &credentials).await.is_ok());

    server.panic_next_send();
    let envelope =
        Envelope::new(sender.address.clone(), [fixture.recipient.address.clone()]).unwrap();
    let send = {
        let server = server.clone();
        tokio::spawn(async move {
            server
                .send(&sender, &credentials, &envelope, b"x", &SendAttempt::new(1))
                .await
        })
    };
    assert!(send.await.unwrap_err().is_panic());
    assert_eq!(server.sent().len(), 0);
}

/// An outage refuses new connections and ends the open sessions for
/// good; afterwards, new connections work.
#[tokio::test]
async fn an_outage_closes_sessions_and_refuses_connections() {
    let f = fixture();
    let server = InMemoryMailServer::new();
    server.add_user("anna@pulse.example", &Secret::from("anna-pw".to_owned()));
    let mut open = server
        .connect(&f.sender, &f.sender_credentials)
        .await
        .unwrap();

    server.set_offline(true);

    assert!(matches!(
        server.connect(&f.sender, &f.sender_credentials).await,
        Err(CoreError::Network(_))
    ));
    assert!(matches!(
        open.folder_status("INBOX").await,
        Err(CoreError::Network(_))
    ));
    assert!(matches!(
        open.list_folders().await,
        Err(CoreError::Network(_))
    ));
    assert!(open.is_closed());
    server.set_offline(false);
    assert!(open.is_closed(), "a dropped connection stays dropped");
    let mut fresh = server
        .connect(&f.sender, &f.sender_credentials)
        .await
        .unwrap();
    assert!(fresh.folder_status("INBOX").await.is_ok());
}

#[test]
fn flags_of_reads_a_message_flags() {
    let server = InMemoryMailServer::new();
    server.add_user("anna@pulse.example", &Secret::from("anna-pw".to_owned()));
    let uid = server
        .deliver("anna@pulse.example", "INBOX", b"Subject: x\r\n\r\nx", None)
        .unwrap();

    assert_eq!(
        server.flags_of("anna@pulse.example", "INBOX", uid),
        Some(MessageFlags::default())
    );
    assert_eq!(
        server.flags_of("anna@pulse.example", "INBOX", uid + 1),
        None
    );
}
