//! Tests of [`AccountService`](super::AccountService).

use super::*;
use crate::events::CoreEvent;
use crate::facade::{NewAccount, SignIn};
use crate::model::{AuthMethod, Endpoint, OutboxState, ProviderKind, Security};
use crate::ports::{
    AccountRepo, BlobStore, ConversationRepo, MessageRepo, OutboxRepo, SecretStore, WorkerControl,
};
use crate::services::{SendRequest, SendService};
use crate::testing::fixtures::mailbox;
use crate::testing::{
    FakeAuthenticator, FixedClock, InMemoryBlobStore, InMemoryMailServer, InMemorySecretStore,
    InMemoryStore, RecordingNotifier, RecordingWorkers, WorkerCall, mail_reader, mail_writer,
};
use crate::{CoreError, Timestamp};

pub(super) const ANNA: &str = "anna@pulse.example";

/// How long a wait that should end at once may take.
const PATIENCE: std::time::Duration = std::time::Duration::from_secs(5);

pub(super) struct Fixture {
    pub(super) store: Arc<InMemoryStore>,
    pub(super) blobs: Arc<InMemoryBlobStore>,
    pub(super) secrets: Arc<InMemorySecretStore>,
    pub(super) auth: Arc<FakeAuthenticator>,
    pub(super) workers: Arc<RecordingWorkers>,
    pub(super) server: InMemoryMailServer,
    pub(super) events: EventBus,
    pub(super) notifier: Arc<RecordingNotifier>,
    pub(super) service: AccountService,
}

pub(super) fn fixture() -> Fixture {
    let store = Arc::new(InMemoryStore::new());
    let blobs = Arc::new(InMemoryBlobStore::new());
    let server = InMemoryMailServer::new();
    server.add_user(ANNA, &Secret::from("anna-pw".to_owned()));
    let secrets = Arc::new(InMemorySecretStore::new());
    let auth = Arc::new(FakeAuthenticator::new());
    let clock = Arc::new(FixedClock::new(Timestamp::from_millis(1_000)));
    let credentials = Arc::new(CredentialService::new(
        secrets.clone(),
        auth.clone(),
        clock.clone(),
    ));
    let workers = Arc::new(RecordingWorkers::new());
    let events = EventBus::default();
    let notifier = Arc::new(RecordingNotifier::new());
    let service = AccountService::new(AccountPorts {
        store: store.clone(),
        blobs: blobs.clone(),
        transport: Arc::new(server.clone()),
        credentials,
        keys: mail_reader(store.clone(), secrets.clone(), clock.clone()).0,
        workers: workers.clone(),
        clock,
        events: events.clone(),
        notifier: notifier.clone(),
    });
    Fixture {
        store,
        blobs,
        secrets,
        auth,
        workers,
        server,
        events,
        notifier,
        service,
    }
}

fn endpoint(host: &str) -> Option<Endpoint> {
    Some(Endpoint {
        host: host.into(),
        port: 993,
        security: Security::Tls,
    })
}

pub(super) fn generic(password: &str) -> NewAccount {
    NewAccount {
        address: ANNA.into(),
        display_name: Some("Anna".into()),
        provider: ProviderKind::Generic,
        imap: endpoint("imap.pulse.example"),
        smtp: endpoint("smtp.pulse.example"),
        login: None,
        history_days: Some(30),
        sign_in: SignIn::Password(Secret::from(password.to_owned())),
    }
}

pub(super) fn gmail() -> NewAccount {
    NewAccount {
        provider: ProviderKind::Gmail,
        imap: None,
        smtp: None,
        sign_in: SignIn::OAuth,
        ..generic("unused")
    }
}

impl Fixture {
    pub(super) async fn secret_of(&self, account: &Account) -> Option<Secret> {
        self.secrets.get(account.auth.secret()).await.unwrap()
    }
}

#[tokio::test]
async fn adding_a_password_account_checks_the_sign_in_then_saves_and_starts_it() {
    let f = fixture();
    let mut events = f.events.subscribe();
    let id = f.service.add(generic("anna-pw")).await.unwrap();
    let account = f.store.account(id).await.unwrap();
    assert_eq!(account.address.as_str(), ANNA);
    assert_eq!(account.history_days, Some(30));
    assert!(matches!(account.auth, AuthMethod::Password(_)));
    assert_eq!(
        f.secret_of(&account).await.map(|s| s.expose().to_vec()),
        Some(b"anna-pw".to_vec())
    );
    assert_eq!(f.workers.calls(), [WorkerCall::Start(id)]);
    let mut seen = Vec::new();
    while let Some(event) = events.try_recv() {
        seen.push(event);
    }
    assert!(seen.contains(&CoreEvent::AccountStateChanged { account: id }));
    assert!(seen.contains(&CoreEvent::ConversationsChanged { account: id }));
}

#[tokio::test]
async fn an_account_saved_is_added_even_if_its_worker_does_not_start() {
    let f = fixture();
    let mut events = f.events.subscribe();
    f.workers
        .fail_next_start(CoreError::Validation("shutting down".into()));
    let id = f.service.add(generic("anna-pw")).await.unwrap();
    assert!(f.store.account(id).await.is_ok());
    let mut seen = Vec::new();
    while let Some(event) = events.try_recv() {
        seen.push(event);
    }
    assert!(seen.contains(&CoreEvent::AccountStateChanged { account: id }));
}

#[tokio::test]
async fn a_wrong_password_saves_nothing() {
    let f = fixture();
    let result = f.service.add(generic("wrong")).await;
    assert!(matches!(result, Err(CoreError::Auth(_))), "{result:?}");
    assert!(f.store.accounts().await.unwrap().is_empty());
    assert!(f.secrets.is_empty());
    assert!(f.workers.calls().is_empty());
}

/// Found before the first message, not after it "sends" for days: IMAP
/// works, and the user hears that it is the other server (FR-04).
#[tokio::test]
async fn an_account_that_cannot_send_is_not_added() {
    let f = fixture();
    let refusals = [
        CoreError::Auth("refused".into()),
        CoreError::Network("no answer".into()),
        CoreError::Protocol("certificate".into()),
    ];
    for refusal in refusals {
        f.server.set_smtp_error(Some(refusal.clone()));
        let error = f.service.add(generic("anna-pw")).await.unwrap_err();
        assert_eq!(error, refusal.from_outgoing_server());
        assert!(f.store.accounts().await.unwrap().is_empty());
        assert!(f.secrets.is_empty());
    }
    f.server.set_smtp_error(None);
    f.service.add(generic("anna-pw")).await.unwrap();
}

#[tokio::test]
async fn a_generic_account_needs_both_servers() {
    let f = fixture();
    let mut account = generic("anna-pw");
    account.smtp = None;
    let result = f.service.add(account).await;
    assert!(
        matches!(result, Err(CoreError::Validation(_))),
        "{result:?}"
    );
    assert!(f.store.accounts().await.unwrap().is_empty());
}

#[tokio::test]
async fn a_known_address_is_refused_before_signing_in() {
    let f = fixture();
    f.service.add(generic("anna-pw")).await.unwrap();
    let result = f.service.add(gmail()).await;
    assert!(
        matches!(result, Err(CoreError::Validation(_))),
        "{result:?}"
    );
    assert_eq!(f.auth.authorizations(), 0, "the browser never opened");
    assert_eq!(f.store.accounts().await.unwrap().len(), 1);
}

#[tokio::test]
async fn an_oauth_account_signs_in_in_the_browser() {
    let f = fixture();
    f.auth.push(Ok(FakeAuthenticator::tokens(
        "anna-pw",
        Some("refresh"),
        3_600,
    )));
    let id = f.service.add(gmail()).await.unwrap();
    let account = f.store.account(id).await.unwrap();
    assert!(matches!(account.auth, AuthMethod::OAuth2(_)));
    assert_eq!(account.imap.host, "imap.gmail.com", "the preset");
    assert!(f.secret_of(&account).await.is_some(), "the grant is stored");
    assert_eq!(f.workers.calls(), [WorkerCall::Start(id)]);
}

/// *Cancel* while the browser is open: the sign-in ends at once, stores
/// nothing, and the next one works.
#[tokio::test]
async fn a_cancelled_oauth_sign_in_saves_nothing() {
    let f = fixture();
    f.auth.leave_unanswered(true);

    let adding = async {
        tokio::join!(f.service.add(gmail()), async {
            while f.auth.waiting() == 0 {
                tokio::task::yield_now().await;
            }
            f.service.cancel_add();
        })
        .0
    };
    let added = tokio::time::timeout(PATIENCE, adding).await.unwrap();

    assert!(matches!(added, Err(CoreError::Auth(_))), "{added:?}");
    assert!(f.store.accounts().await.unwrap().is_empty());
    assert!(f.secrets.is_empty());
    f.auth.leave_unanswered(false);
    f.auth.push(Ok(FakeAuthenticator::tokens(
        "anna-pw",
        Some("refresh"),
        3_600,
    )));
    f.service.add(gmail()).await.unwrap();
}

/// *Back* while the server says nothing: nobody waits for the timeouts,
/// minutes long.
#[tokio::test]
async fn cancelling_leaves_a_silent_server_at_once() {
    let f = fixture();
    f.server.hold_connections(true);

    let adding = async {
        tokio::join!(f.service.add(generic("anna-pw")), async {
            f.server.connection_held().await;
            f.service.cancel_add();
        })
        .0
    };
    let added = tokio::time::timeout(PATIENCE, adding).await.unwrap();

    assert!(matches!(added, Err(CoreError::Auth(_))), "{added:?}");
    assert!(f.secrets.is_empty());
    assert!(f.store.accounts().await.unwrap().is_empty());
}

/// Pulse quits, or crashes, while the sign-in is checked: nothing would ever
/// find a secret stored before its account (audit 2026-12-23, item 9).
#[tokio::test]
async fn quitting_during_the_check_leaves_no_secret() {
    let f = fixture();
    f.server.hold_connections(true);
    tokio::select! {
        added = f.service.add(generic("anna-pw")) => panic!("{added:?}"),
        () = f.server.connection_held() => {}
    }
    assert!(f.secrets.is_empty());
    assert!(f.store.accounts().await.unwrap().is_empty());
}

/// The account is saved first: without its secret it is taken back.
#[tokio::test]
async fn an_account_whose_secret_is_refused_is_not_added() {
    let f = fixture();
    f.secrets.set_denied(true);
    let added = f.service.add(generic("anna-pw")).await;
    assert!(matches!(added, Err(CoreError::Storage(_))), "{added:?}");
    assert!(f.store.accounts().await.unwrap().is_empty());
    assert!(f.store.accounts_being_deleted().await.unwrap().is_empty());
    assert!(f.workers.calls().is_empty());
    f.secrets.set_denied(false);
    f.service.add(generic("anna-pw")).await.unwrap();
}

/// *Cancel* after the browser, while the server is checked.
#[tokio::test]
async fn an_account_cancelled_during_the_check_leaves_no_secret() {
    let f = fixture();
    f.server.hold_connections(true);
    f.auth.push(Ok(FakeAuthenticator::tokens(
        "anna-pw",
        Some("refresh"),
        3_600,
    )));

    let (added, ()) = tokio::join!(f.service.add(gmail()), async {
        f.server.connection_held().await;
        f.service.cancel_add();
    });

    assert!(matches!(added, Err(CoreError::Auth(_))), "{added:?}");
    assert!(f.secrets.is_empty());
    assert!(f.store.accounts().await.unwrap().is_empty());
}

#[test]
fn a_build_without_a_client_id_has_no_browser_sign_in() {
    let f = fixture();
    f.auth.without_oauth_for(ProviderKind::Outlook);
    assert!(f.service.signs_in_in_browser(ProviderKind::Gmail));
    assert!(!f.service.signs_in_in_browser(ProviderKind::Outlook));
    assert!(!f.service.signs_in_in_browser(ProviderKind::Generic));
}

#[tokio::test]
async fn a_failed_oauth_sign_in_saves_nothing() {
    let f = fixture();
    f.auth.push(Ok(FakeAuthenticator::tokens(
        "not-accepted",
        Some("refresh"),
        3_600,
    )));
    let result = f.service.add(gmail()).await;
    assert!(matches!(result, Err(CoreError::Auth(_))), "{result:?}");
    assert!(f.store.accounts().await.unwrap().is_empty());
    assert!(f.secrets.is_empty(), "the grant was not stored");
}

#[tokio::test]
async fn removing_an_account_stops_it_and_deletes_rows_blobs_and_secrets() {
    let f = fixture();
    let id = f.service.add(generic("anna-pw")).await.unwrap();
    let account = f.store.account(id).await.unwrap();
    let job = queue_send(&f, id).await;
    let mime = f.store.outbox_job(job).await.unwrap().mime_blob;
    assert!(f.blobs.get(mime).await.is_ok());

    f.service.remove(id).await.unwrap();

    assert!(matches!(
        f.store.account(id).await,
        Err(CoreError::NotFound(_))
    ));
    assert!(f.blobs.get(mime).await.is_err(), "the outbox file is gone");
    assert!(
        f.secret_of(&account).await.is_none(),
        "the password is gone"
    );
    assert_eq!(f.notifier.withdrawals(), 1, "its notices quote its mail");
    assert_eq!(
        f.workers.calls(),
        [WorkerCall::Start(id), WorkerCall::Stop(id)]
    );
}

#[tokio::test]
async fn removing_an_account_with_a_send_in_flight_restarts_it() {
    let f = fixture();
    let id = f.service.add(generic("anna-pw")).await.unwrap();
    let job = queue_send(&f, id).await;
    let mut sending = f.store.outbox_job(job).await.unwrap();
    sending.start_sending().unwrap();
    f.store
        .save_job(&sending, OutboxState::Queued)
        .await
        .unwrap();

    let result = f.service.remove(id).await;
    assert!(
        matches!(result, Err(CoreError::Validation(_))),
        "{result:?}"
    );
    assert!(f.store.account(id).await.is_ok());
    assert_eq!(
        f.workers.calls(),
        [
            WorkerCall::Start(id),
            WorkerCall::Stop(id),
            WorkerCall::Start(id)
        ]
    );
}

#[tokio::test]
async fn an_uncertain_send_does_not_block_removal() {
    let f = fixture();
    let id = f.service.add(generic("anna-pw")).await.unwrap();
    let job = queue_send(&f, id).await;
    let mut uncertain = f.store.outbox_job(job).await.unwrap();
    uncertain.start_sending().unwrap();
    f.store
        .save_job(&uncertain, OutboxState::Queued)
        .await
        .unwrap();
    uncertain
        .recover_interrupted(Timestamp::from_millis(3_000), ProviderKind::Generic)
        .unwrap();
    f.store
        .save_job(&uncertain, OutboxState::Sending)
        .await
        .unwrap();
    assert_eq!(uncertain.state, OutboxState::Uncertain);

    f.service.remove(id).await.unwrap();
    assert!(matches!(
        f.store.account(id).await,
        Err(CoreError::NotFound(_))
    ));
}

#[tokio::test]
async fn set_password_and_sign_in_again_wake_the_workers() {
    let f = fixture();
    let id = f.service.add(generic("anna-pw")).await.unwrap();
    f.service
        .set_password(id, Secret::from("new-pw".to_owned()))
        .await
        .unwrap();
    let account = f.store.account(id).await.unwrap();
    assert_eq!(
        f.secret_of(&account).await.map(|s| s.expose().to_vec()),
        Some(b"new-pw".to_vec())
    );
    assert_eq!(
        f.workers.calls()[1..],
        [WorkerCall::SyncNow(Some(id)), WorkerCall::WakeOutbox]
    );
    assert!(
        matches!(
            f.service.sign_in_again(id).await,
            Err(CoreError::Validation(_))
        ),
        "a password account has no browser sign-in"
    );
}

#[tokio::test]
async fn views_join_accounts_with_their_activity() {
    let f = fixture();
    let id = f.service.add(generic("anna-pw")).await.unwrap();
    let views = f.service.views().await.unwrap();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].account.id, id);
    assert_eq!(views[0].activity, f.workers.activity(id));
}

async fn queue_send(f: &Fixture, account: AccountId) -> crate::OutboxJobId {
    let chat = f
        .store
        .open_direct(
            account,
            &mailbox("ben@pulse.example", None),
            Timestamp::from_millis(1),
        )
        .await
        .unwrap();
    let send = SendService::new(
        f.store.clone(),
        f.blobs.clone(),
        mail_writer(
            f.store.clone(),
            f.blobs.clone(),
            Arc::new(InMemorySecretStore::new()),
            Arc::new(FixedClock::new(Timestamp::from_millis(2_000))),
        ),
        Arc::new(RecordingWorkers::new()),
        Arc::new(FixedClock::new(Timestamp::from_millis(2_000))),
        EventBus::default(),
    );
    send.send(SendRequest {
        conversation: chat.id,
        body_text: "Hi Ben".into(),
        bcc: Vec::new(),
        attachments: Vec::new(),
        reply_to: None,
        forward_of: None,
        encrypted: false,
        reveals_encrypted: false,
        draft_revision: None,
        send_at: None,
        from: None,
        to: None,
        unsigned: false,
    })
    .await
    .unwrap()
}

/// Settings counts the mail Pulse could not read, not the mail the server
/// only held back: that comes later by itself.
#[tokio::test]
async fn an_account_says_how_much_mail_is_unreadable() {
    let f = fixture();
    let account = crate::testing::fixtures::account();
    f.store.insert_account(&account).await.unwrap();
    let at = |uid, reason| {
        let location = crate::model::MessageLocation {
            folder: "INBOX".into(),
            uidvalidity: 1,
            uid,
        };
        crate::model::UnreadableMessage::new(location, reason, Timestamp::from_millis(1))
    };
    let batch = crate::model::IngestBatch {
        account_id: account.id,
        messages: Vec::new(),
        unreadable: vec![
            at(1, UnreadableReason::NotParseable),
            at(2, UnreadableReason::RefusedByServer),
            at(3, UnreadableReason::Unavailable),
        ],
        cursor: None,
        received_at: Timestamp::from_millis(1),
    };
    f.store.ingest(&batch).await.unwrap();
    assert_eq!(f.service.views().await.unwrap()[0].unreadable, 2);
}
