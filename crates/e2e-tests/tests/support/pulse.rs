//! What the tests through `PulseRuntime` share: a machine that survives
//! restarts, GreenMail accounts and polling. Included with `#[path]` by
//! the tests that use it, so the lower-level GreenMail tests do not
//! compile it unused.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use pulse_core::facade::{NewAccount, SignIn};
use pulse_core::model::{AccountActivity, Endpoint, ProviderKind, Security};
use pulse_core::testing::{
    FakeAddressBook, FakeAuthenticator, FakeOwnerCheck, FakeServerFinder, FakeUnsubscriber,
    InMemorySecretStore, RecordingNotifier,
};
use pulse_core::views::MessageView;
use pulse_core::{AccountId, Secret};
use pulse_email::{EmailTransport, TlsTrust, TransportConfig};
use pulse_runtime::{Adapters, PulseRuntime};

use crate::support::{greenmail_certificate, port, raw_imap};

pub const ANNA: &str = "anna@pulse.example";
pub const BEN: &str = "ben@pulse.example";

/// What survives a restart: the keychain and the notices shown.
pub struct Machine {
    pub pin: [u8; 32],
    pub secrets: Arc<InMemorySecretStore>,
    pub notices: Arc<RecordingNotifier>,
}

impl Machine {
    /// A fresh machine for the GreenMail at `host`, after `setup` ran as
    /// Anna and Ben (`NO` answers are fine: an earlier test on the same
    /// container already did it).
    pub fn for_greenmail(host: &str, setup: &[&str]) -> Self {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let pin = runtime.block_on(greenmail_certificate(host, port("PULSE_GREENMAIL_IMAPS")));
        for (login, password) in [(ANNA, "anna-pw"), (BEN, "ben-pw")] {
            runtime.block_on(raw_imap(host, login, password, setup));
        }
        Machine {
            pin,
            secrets: Arc::new(InMemorySecretStore::new()),
            notices: Arc::new(RecordingNotifier::new()),
        }
    }

    pub fn start(&self, dir: &Path) -> PulseRuntime {
        let adapters = Adapters {
            secrets: self.secrets.clone(),
            transport: Arc::new(EmailTransport::new(TransportConfig {
                trust: TlsTrust::Pinned(self.pin),
                ..TransportConfig::default()
            })),
            finder: Arc::new(FakeServerFinder::new()),
            unsubscriber: Arc::new(FakeUnsubscriber::new()),
            authenticator: Arc::new(FakeAuthenticator::new()),
            notifier: self.notices.clone(),
            address_book: Arc::new(FakeAddressBook::new()),
            owner_check: Arc::new(FakeOwnerCheck::new()),
        };
        PulseRuntime::start(dir, adapters).unwrap()
    }
}

pub fn greenmail_account(address: &str, name: &str, password: &str, host: &str) -> NewAccount {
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
pub fn wait_for(what: &str, check: impl FnMut() -> bool) {
    wait_or_explain(what, check, String::new);
}

/// [`wait_for`]; if it never happens, the failure adds what `explain`
/// finds: a failure seen once on CI must be enough to tell the cause.
pub fn wait_or_explain(
    what: &str,
    mut check: impl FnMut() -> bool,
    explain: impl FnOnce() -> String,
) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while !check() {
        if Instant::now() >= deadline {
            panic!("never happened: {what} {}", explain());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

pub fn all_idle(runtime: &PulseRuntime, accounts: &[AccountId]) -> bool {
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
pub fn tagged(
    runtime: &PulseRuntime,
    account: AccountId,
    peer: &str,
    token: &str,
) -> Vec<MessageView> {
    let pulse = runtime.pulse();
    runtime.handle().block_on(async {
        let chat = pulse.start_chat(account, peer.into(), None).await.unwrap();
        let page = pulse.conversation_page(chat, None, 200).await.unwrap();
        page.into_iter()
            .filter(|view| view.message.body_text.contains(token))
            .collect()
    })
}
