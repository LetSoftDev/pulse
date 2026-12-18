//! Pulse end to end through `PulseRuntime` and the facade, against
//! GreenMail, with every real adapter but the keychain, the browser and
//! the system notifications. Run with `cargo xtask test-integration`.
//!
//! Anna and Ben are two accounts of one Pulse. Anna writes to Ben; Ben's
//! sync stores the message once and notifies, Anna's copy becomes `Sent`,
//! and a restart on the same data directory keeps both, once.
//!
//! Other tests use the same GreenMail users, so this one finds its
//! message by a token in the text rather than counting the mailbox.

#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use pulse_core::events::{CoreEvent, EventStream};
use pulse_core::facade::{NewAccount, SignIn};
use pulse_core::model::{AccountActivity, Endpoint, MessageStatus, Notice, ProviderKind, Security};
use pulse_core::services::SendRequest;
use pulse_core::testing::{FakeAuthenticator, InMemorySecretStore, RecordingNotifier};
use pulse_core::views::MessageView;
use pulse_core::{AccountId, Secret};
use pulse_email::{EmailTransport, TlsTrust, TransportConfig};
use pulse_runtime::{Adapters, PulseRuntime};
use support::{env, greenmail_certificate, port, raw_imap};

mod support;

const ANNA: &str = "anna@pulse.example";
const BEN: &str = "ben@pulse.example";

/// What survives a restart: the keychain and the notices shown.
struct Machine {
    pin: [u8; 32],
    secrets: Arc<InMemorySecretStore>,
    notices: Arc<RecordingNotifier>,
}

impl Machine {
    fn start(&self, dir: &Path) -> PulseRuntime {
        let adapters = Adapters {
            secrets: self.secrets.clone(),
            transport: Arc::new(EmailTransport::new(TransportConfig {
                trust: TlsTrust::Pinned(self.pin),
                ..TransportConfig::default()
            })),
            authenticator: Arc::new(FakeAuthenticator::new()),
            notifier: self.notices.clone(),
        };
        PulseRuntime::start(dir, adapters).unwrap()
    }
}

fn greenmail_account(address: &str, name: &str, password: &str, host: &str) -> NewAccount {
    let endpoint = |variable| {
        Some(Endpoint {
            host: host.to_owned(),
            port: port(variable),
            security: Security::Tls,
        })
    };
    NewAccount {
        address: address.into(),
        display_name: Some(name.into()),
        provider: ProviderKind::Generic,
        imap: endpoint("PULSE_GREENMAIL_IMAPS"),
        smtp: endpoint("PULSE_GREENMAIL_SMTPS"),
        login: None,
        history_days: Some(30),
        sign_in: SignIn::Password(Secret::from(password.to_owned())),
    }
}

/// Polls `check` for up to a minute of real time.
fn wait_for(what: &str, mut check: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while !check() {
        assert!(Instant::now() < deadline, "never happened: {what}");
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn all_idle(runtime: &PulseRuntime, accounts: &[AccountId]) -> bool {
    let views = runtime
        .handle()
        .block_on(runtime.pulse().accounts())
        .unwrap();
    accounts.iter().all(|id| {
        views
            .iter()
            .any(|view| view.account.id == *id && view.activity == AccountActivity::Idle)
    })
}

/// The messages of `account`'s chat with `peer` whose text holds `token`.
fn tagged(runtime: &PulseRuntime, account: AccountId, peer: &str, token: &str) -> Vec<MessageView> {
    let pulse = runtime.pulse();
    runtime.handle().block_on(async {
        let chat = pulse.start_chat(account, peer.into(), None).await.unwrap();
        let page = pulse.conversation_page(chat, None, 200).await.unwrap();
        page.into_iter()
            .filter(|view| view.message.body_text.contains(token))
            .collect()
    })
}

/// Waits until every account finished a sync pass reported on `events`.
fn wait_for_passes(runtime: &PulseRuntime, events: &mut EventStream, accounts: &[AccountId]) {
    let mut left = accounts.to_vec();
    let waiting = async {
        while !left.is_empty() {
            match events.recv().await {
                Some(CoreEvent::SyncProgress { account }) => left.retain(|a| *a != account),
                Some(CoreEvent::Resynced) => left.clear(),
                Some(_) => {}
                None => panic!("the event bus closed"),
            }
        }
    };
    runtime
        .handle()
        .block_on(async { tokio::time::timeout(Duration::from_secs(60), waiting).await })
        .expect("a sync pass of every account");
}

#[test]
#[ignore = "needs GreenMail: cargo xtask test-integration"]
fn pulse_end_to_end_through_the_runtime() {
    let host = env("PULSE_GREENMAIL_HOST");
    let setup = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let pin = setup.block_on(greenmail_certificate(&host, port("PULSE_GREENMAIL_IMAPS")));
    for (login, password) in [(ANNA, "anna-pw"), (BEN, "ben-pw")] {
        // `NO` when an earlier test on the same container made it.
        setup.block_on(raw_imap(&host, login, password, &["CREATE Sent"]));
    }
    drop(setup);
    let machine = Machine {
        pin,
        secrets: Arc::new(InMemorySecretStore::new()),
        notices: Arc::new(RecordingNotifier::new()),
    };
    let dir = tempfile::tempdir().unwrap();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let token = format!("token{nanos}");

    let runtime = machine.start(dir.path());
    let pulse = runtime.pulse();
    let handle = runtime.handle();
    let anna = handle
        .block_on(pulse.add_account(greenmail_account(ANNA, "Anna", "anna-pw", &host)))
        .unwrap();
    let ben = handle
        .block_on(pulse.add_account(greenmail_account(BEN, "Ben", "ben-pw", &host)))
        .unwrap();
    // Mail sent after the first passes is new mail, not history.
    wait_for("both accounts idle", || all_idle(&runtime, &[anna, ben]));

    let chat = handle
        .block_on(pulse.start_chat(anna, BEN.into(), Some("Ben".into())))
        .unwrap();
    handle
        .block_on(pulse.send_message(SendRequest {
            conversation: chat,
            body_text: format!("{token} lunch at noon?"),
            bcc: Vec::new(),
            attachments: Vec::new(),
            reply_to: None,
            forward_of: None,
            draft_revision: None,
        }))
        .unwrap();

    wait_for("Ben has the message", || {
        tagged(&runtime, ben, ANNA, &token).len() == 1
    });
    wait_for("Anna's copy is sent", || {
        let mine = tagged(&runtime, anna, BEN, &token);
        mine.len() == 1 && mine[0].message.status == MessageStatus::Sent
    });
    let about_it = |notice: &Notice| {
        matches!(notice, Notice::NewMessage { sender: Some(name), text: Some(text), .. }
            if name == "Anna" && text.contains(&token))
    };
    wait_for("Ben is notified", || {
        machine.notices.notices().iter().any(about_it)
    });
    let notices = machine.notices.notices();
    assert_eq!(notices.iter().filter(|n| about_it(n)).count(), 1);
    drop(pulse);
    runtime.shutdown();

    let again = machine.start(dir.path());
    let mut events = again.pulse().subscribe();
    wait_for("both accounts idle again", || {
        all_idle(&again, &[anna, ben])
    });
    again.pulse().sync_now(None);
    wait_for_passes(&again, &mut events, &[anna, ben]);
    assert_eq!(tagged(&again, ben, ANNA, &token).len(), 1);
    let mine = tagged(&again, anna, BEN, &token);
    assert_eq!(mine.len(), 1);
    assert_eq!(mine[0].message.status, MessageStatus::Sent);
    assert!(mine[0].outbox.is_none(), "the sent job is gone");
    again.shutdown();
}
