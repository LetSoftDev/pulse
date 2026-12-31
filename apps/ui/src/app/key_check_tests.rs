//! Someone's key over `FakeCore` (ADR 0028): the card, the dialog and what
//! it does to the lock.

use std::path::PathBuf;
use std::pin::Pin;
use std::time::Duration;

use dioxus::html::{FileData, NativeFileData, bytes::Bytes};
use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::model::{KeyDecision, Lock, PublicKey};
use pulse_core::ports::Clock;
use pulse_core::testing::fixtures::addr;
use pulse_core::testing::{FakeCore, FakeOpenPgp};
use pulse_core::{ConversationId, CoreResult};

use super::harness::Harness;
use super::state::Pane;
use super::tests::open_with_composer;
use super::{encryption, key_check, menu_commands};
use crate::i18n::EN;

const ANNA: &str = "anna@pulse.example";

fn ok<T>(result: CoreResult<T>) -> T {
    result.unwrap_or_else(|error| panic!("{error:?}"))
}

/// The app with encryption on and a chat with Anna, whose first key is known.
async fn with_annas_key(fake: &FakeCore) -> (Harness, ConversationId, PublicKey) {
    let account = fake.world.account.id;
    ok(fake.core.enable_encryption(account).await);
    let chat = fake.seed_incoming("m1@pulse.example", ANNA, "Hello", 1_000);
    let chat = chat.await;
    let first = fake.world.knows_key(ANNA, false).await;
    (Harness::running(fake, true), chat, first)
}

/// Another key of Anna's comes with mail, a minute later.
async fn another_key_comes(fake: &FakeCore) -> PublicKey {
    fake.world.clock.advance(Duration::from_secs(60));
    let second = FakeOpenPgp::key_of(ANNA, 2);
    fake.world.learns(ANNA, second, false).await
}

/// Opens the dialog about Anna's key and waits until it shows `text`.
async fn open_dialog(app: &mut Harness, fake: &FakeCore, text: &str) -> String {
    let account = fake.world.account.id;
    app.act(|state| key_check::ask(state, account, addr(ANNA)));
    app.until(text, |html| {
        html.contains("dialog-title") && html.contains(text)
    })
    .await
}

fn decide(app: &Harness, fake: &FakeCore, decision: KeyDecision) {
    let core = fake.core.clone();
    app.act(|state| key_check::decide(core, state, decision, &EN));
}

/// The key known for Anna, and whether it was compared.
async fn known(fake: &FakeCore) -> Option<(PublicKeyId, bool)> {
    let keys = ok(fake.core.person_keys(addr(ANNA)).await);
    let known = keys.into_iter().next()?.known?;
    Some((known.fingerprint, known.verified))
}

type PublicKeyId = pulse_core::model::Fingerprint;

#[tokio::test(flavor = "multi_thread")]
async fn the_card_tells_about_the_key() {
    let fake = FakeCore::new().await;
    fake.seed_incoming("m1@pulse.example", ANNA, "Hello", 1_000)
        .await;
    let mut app = Harness::running(&fake, true);
    app.act(|state| {
        let mut pane = state.pane;
        pane.set(Pane::People);
    });
    let html = app
        .until("the card", |html| html.contains("person-contact"))
        .await;
    assert!(!html.contains(EN.key_label), "encryption is off: {html}");

    ok(fake.core.enable_encryption(fake.world.account.id).await);
    app.until("no key yet", |html| {
        html.contains(EN.key_label) && html.contains(EN.key_unknown)
    })
    .await;
    // Mail brings one: the list of the chats changes with it.
    fake.world.knows_key(ANNA, false).await;
    fake.seed_incoming("m2@pulse.example", ANNA, "My key", 2_000)
        .await;
    app.until("her key", |html| html.contains(EN.key_not_compared))
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn comparing_the_numbers_is_remembered_and_taken_back() {
    let fake = FakeCore::new().await;
    let (mut app, _, first) = with_annas_key(&fake).await;
    let html = open_dialog(&mut app, &fake, EN.key_matches).await;
    assert!(html.contains(EN.key_yours) && html.contains(EN.key_compare));
    assert!(app.act(menu_commands::asks_something));

    decide(
        &app,
        &fake,
        KeyDecision::Verified(first.fingerprint.clone()),
    );
    app.until("compared", |html| html.contains(EN.key_take_back))
        .await;
    assert_eq!(known(&fake).await, Some((first.fingerprint.clone(), true)));

    decide(
        &app,
        &fake,
        KeyDecision::NotVerified(first.fingerprint.clone()),
    );
    app.until("not compared", |html| html.contains(EN.key_matches))
        .await;
    assert_eq!(known(&fake).await, Some((first.fingerprint, false)));

    app.act(key_check::close);
    app.until("closed", |html| !html.contains("dialog-title"))
        .await;
}

/// Until the user says which key is right, a closed lock holds back.
#[tokio::test(flavor = "multi_thread")]
async fn a_changed_key_waits_for_an_answer() {
    let fake = FakeCore::new().await;
    let (mut app, chat, _) = with_annas_key(&fake).await;
    ok(fake.core.set_lock(chat, Lock::Closed).await);
    let second = another_key_comes(&fake).await;
    open_with_composer(&mut app, chat).await;
    let reason = (EN.lock_key_changed)(ANNA, 0);
    let html = app.until("the reason", |html| html.contains(&reason)).await;
    assert!(html.contains(EN.lock_look_at_key), "{html}");

    let html = open_dialog(&mut app, &fake, EN.key_new_text).await;
    assert!(!html.contains(EN.key_matches), "first the question: {html}");
    decide(&app, &fake, KeyDecision::Accept(second.fingerprint.clone()));
    app.until("the answer", |html| {
        !html.contains(EN.key_new_text) && !html.contains(&reason)
    })
    .await;
    assert_eq!(known(&fake).await, Some((second.fingerprint, false)));
}

/// She asks for encrypted mail, and nothing else has closed the lock yet.
#[tokio::test(flavor = "multi_thread")]
async fn accepting_a_key_opens_no_lock() {
    let fake = FakeCore::new().await;
    let (mut app, chat, first) = with_annas_key(&fake).await;
    fake.world.learns(ANNA, first, true).await;
    let second = another_key_comes(&fake).await;
    open_with_composer(&mut app, chat).await;
    let closed = |html: &str| html.contains(EN.encrypted_placeholder);
    app.until("the question", |html| {
        closed(html) && html.contains(EN.lock_look_at_key)
    })
    .await;
    open_dialog(&mut app, &fake, EN.key_new_text).await;
    decide(&app, &fake, KeyDecision::Accept(second.fingerprint));
    let html = app
        .until("the answer", |html| !html.contains(EN.lock_look_at_key))
        .await;
    assert!(closed(&html), "{html}");
    app.run_for(Duration::from_millis(100)).await;
    app.until("the same lock", closed).await;
}

/// What the user saw is no longer what there is: they look again.
#[tokio::test(flavor = "multi_thread")]
async fn an_answer_about_another_key_is_refused() {
    let fake = FakeCore::new().await;
    let (mut app, _, first) = with_annas_key(&fake).await;
    open_dialog(&mut app, &fake, EN.key_matches).await;
    let stranger = FakeOpenPgp::key_of(ANNA, 7).fingerprint;
    decide(&app, &fake, KeyDecision::Verified(stranger));
    app.until("the refusal", |html| html.contains(EN.error_key_changed))
        .await;
    assert_eq!(known(&fake).await, Some((first.fingerprint, false)));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_key_is_taken_from_a_file() {
    let fake = FakeCore::new().await;
    ok(fake.core.enable_encryption(fake.world.account.id).await);
    let mut app = Harness::running(&fake, true);
    open_dialog(&mut app, &fake, EN.key_unknown_text).await;
    let pick = |app: &Harness, bytes: &[u8], size: u64| {
        let file = FileData::new(Picked(bytes.to_vec(), size));
        let core = fake.core.clone();
        app.act(|state| key_check::load(core, state, file, &EN));
    };

    pick(&app, b"a shopping list", 15);
    app.until("the refusal", |html| html.contains(EN.error_not_a_key_file))
        .await;
    let key = FakeOpenPgp::key_of(ANNA, 1);
    pick(&app, &key.bytes, 1024 * 1024 + 1);
    app.run_for(Duration::from_millis(200)).await;
    assert_eq!(known(&fake).await, None, "too large to be a key");

    pick(&app, &key.bytes, 100);
    let html = app
        .until("the key", |html| html.contains(EN.key_matches))
        .await;
    assert!(!html.contains(EN.error_not_a_key_file), "{html}");
    assert_eq!(known(&fake).await, Some((key.fingerprint.clone(), false)));

    pick(&app, &key.bytes, 100);
    app.until("the same key", |html| html.contains(EN.key_loaded_known))
        .await;
}

/// The question about a key its owner has revoked goes, and says why.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_revokes_the_offered_key_ends_the_question() {
    let fake = FakeCore::new().await;
    let (mut app, _, _) = with_annas_key(&fake).await;
    let second = another_key_comes(&fake).await;
    open_dialog(&mut app, &fake, EN.key_new_text).await;
    let revoked = FakeOpenPgp::copy_of(&second, fake.world.clock.now(), true);
    let file = FileData::new(Picked(revoked.bytes, 100));
    let core = fake.core.clone();
    app.act(|state| key_check::load(core, state, file, &EN));
    app.until("the end of the question", |html| {
        html.contains(EN.error_key_not_usable) && !html.contains(EN.key_new_text)
    })
    .await;
}

/// The other person's key may be on screen when the answer is stored.
#[tokio::test(flavor = "multi_thread")]
async fn a_refusal_is_not_said_about_somebody_else() {
    let fake = FakeCore::new().await;
    let (mut app, _, _) = with_annas_key(&fake).await;
    open_dialog(&mut app, &fake, EN.key_matches).await;
    let stranger = FakeOpenPgp::key_of(ANNA, 7).fingerprint;
    decide(&app, &fake, KeyDecision::Verified(stranger));
    let account = fake.world.account.id;
    app.act(|state| key_check::ask(state, account, addr("ben@pulse.example")));
    app.run_for(Duration::from_millis(200)).await;
    let clean = app.act(|state| {
        let checking = state.checking_key.peek();
        checking
            .as_ref()
            .is_some_and(|checked| checked.problem.is_none())
    });
    assert!(clean);
}

/// Until Ben's keys are read, Anna's are what was read last.
#[tokio::test]
async fn nobody_sees_a_key_under_another_name() {
    let fake = FakeCore::new().await;
    ok(fake.core.enable_encryption(fake.world.account.id).await);
    fake.world.knows_key(ANNA, false).await;
    let keys = ok(fake.core.person_keys(addr(ANNA)).await);
    let read = [(ANNA.to_owned(), keys)];
    assert_eq!(key_check::keys_of(&read, ANNA).len(), 1);
    assert!(key_check::keys_of(&read, "ben@pulse.example").is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_own_key_is_replaced_and_its_public_half_saved() {
    let fake = FakeCore::new().await;
    let (mut app, _, _) = with_annas_key(&fake).await;
    let account = fake.world.account.id;
    let own = async || ok(fake.core.accounts().await)[0].encryption_key.clone();
    let before = own().await;
    app.act(|state| {
        let mut pane = state.pane;
        pane.set(Pane::Settings);
        encryption::ask(state, account, "me@pulse.example".into(), true);
    });
    app.until("the question", |html| {
        html.contains(EN.replace_key_question) && html.contains(EN.replace_key_detail)
    })
    .await;
    assert_eq!(own().await, before, "nothing before the yes");
    let core = fake.core.clone();
    app.act(|state| encryption::make(core, state, &EN));
    app.until("the answer", |html| !html.contains(EN.replace_key_question))
        .await;
    assert!(own().await.is_some() && own().await != before);

    let env = app.env();
    app.act(|state| {
        encryption::save_public_key(&env, state, (account, "me@pulse.example"), &EN);
    });
    let name = "me@pulse.example public key.asc";
    app.until("the note", |html| html.contains(&(EN.saved_to)(name)))
        .await;
    let file = ok(fake.core.public_key_file(account).await);
    let saved = app.saved.lock().map(|saved| saved.clone()).ok();
    assert_eq!(saved, Some(vec![(name.to_owned(), file)]));
}

/// A picked file: its bytes, and the size it says it has.
#[derive(Clone)]
struct Picked(Vec<u8>, u64);

type Reading<T> = Pin<Box<dyn Future<Output = Result<T, dioxus::CapturedError>> + 'static>>;

impl NativeFileData for Picked {
    fn name(&self) -> String {
        "key.asc".into()
    }
    fn size(&self) -> u64 {
        self.1
    }
    fn last_modified(&self) -> u64 {
        0
    }
    fn path(&self) -> PathBuf {
        "/key.asc".into()
    }
    fn content_type(&self) -> Option<String> {
        None
    }
    fn read_bytes(&self) -> Reading<Bytes> {
        let bytes = self.0.clone();
        Box::pin(async move { Ok(bytes.into()) })
    }
    fn byte_stream(
        &self,
    ) -> Pin<
        Box<dyn futures_util::Stream<Item = Result<Bytes, dioxus::CapturedError>> + 'static + Send>,
    > {
        Box::pin(futures_util::stream::empty())
    }
    fn read_string(&self) -> Reading<String> {
        Box::pin(async { Err(dioxus::CapturedError::msg("not text")) })
    }
    fn inner(&self) -> &dyn std::any::Any {
        self
    }
}
