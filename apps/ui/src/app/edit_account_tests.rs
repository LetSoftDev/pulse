//! Changing a connected account over `FakeCore`.

use pulse_core::EmailAddress;
use pulse_core::ports::AccountRepo;
use pulse_core::testing::FakeCore;

use super::*;
use crate::app::harness::Harness;
use crate::i18n::EN;

/// The app with the account's form open, and its own copy of the state.
async fn editing(fake: &FakeCore) -> (Harness, Editing) {
    let mut app = Harness::running(fake, true);
    let account = fake.world.account.clone();
    let editing = app.act(|state| {
        let mut pane = state.pane;
        pane.set(Pane::EditAccount(account.id));
        Editing::new(&account)
    });
    app.until("the form", |html| html.contains(EN.edit_account_title))
        .await;
    (app, editing)
}

fn save(app: &Harness, fake: &FakeCore, editing: Editing) {
    let pulse: Arc<dyn Pulse> = fake.core.clone();
    app.act(|state| editing.save(&pulse, state, &EN));
}

async fn stored(fake: &FakeCore) -> Account {
    let id = fake.world.account.id;
    fake.world.store.account(id).await.unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_form_shows_the_account_but_not_its_password() {
    let fake = FakeCore::new().await;
    let (mut app, _) = editing(&fake).await;
    let account = stored(&fake).await;
    let html = app
        .until("the hosts", |html| html.contains(&account.imap.host))
        .await;
    assert!(html.contains(account.address.as_str()), "{html}");
    assert!(html.contains(EN.field_new_password_hint), "{html}");
    assert!(!html.contains("owner-pw"), "{html}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_saved_change_leads_back_to_the_settings() {
    let fake = FakeCore::new().await;
    let (mut app, mut editing) = editing(&fake).await;
    app.act(|_| {
        editing.typed(Input::Name, "Owner".into());
        editing.typed(Input::History, "3".into());
    });
    save(&app, &fake, editing);
    app.until_state("the settings", |state| *state.pane.peek() == Pane::Settings)
        .await;
    let account = stored(&fake).await;
    assert_eq!(account.display_name.as_deref(), Some("Owner"));
    assert_eq!(account.history_days, None);
}

/// Other addresses and the signature need no sign-in; an address typed but
/// not added is saved too.
#[tokio::test(flavor = "multi_thread")]
async fn other_addresses_and_a_signature_are_saved() {
    let fake = FakeCore::new().await;
    let (mut app, mut editing) = editing(&fake).await;
    app.act(|_| {
        editing.typed(Input::OtherAddress, "no address".into());
        editing.address(AddressChange::Add);
        let error = editing.errors.peek().get(&Field::OtherAddress).copied();
        assert_eq!(error, Some(FieldError::BadAddress));
        for typed in ["a@work.example", "b@work.example"] {
            editing.typed(Input::OtherAddress, typed.into());
            editing.address(AddressChange::Add);
        }
        assert!(editing.errors.peek().is_empty());
        editing.address(AddressChange::Remove(0));
        editing.typed(Input::OtherAddress, "c@work.example".into());
        editing.typed(Input::Signature, "Owner\nPulse\n".into());
    });
    save(&app, &fake, editing);
    app.until_state("the settings", |state| *state.pane.peek() == Pane::Settings)
        .await;
    let account = stored(&fake).await;
    let aliases: Vec<_> = account.aliases.iter().map(EmailAddress::as_str).collect();
    assert_eq!(aliases, ["b@work.example", "c@work.example"]);
    assert_eq!(account.signature.as_deref(), Some("Owner\nPulse"));
}

/// A refused password shows at its field, and the form stays.
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_password_is_marked() {
    let fake = FakeCore::new().await;
    let (mut app, mut editing) = editing(&fake).await;
    app.act(|_| editing.typed(Input::Password, "wrong".into()));
    save(&app, &fake, editing);
    app.until_state("the refusal", |_| {
        editing.errors.peek().get(&Field::Password) == Some(&FieldError::Refused)
    })
    .await;
    app.act(|state| {
        assert!(!*editing.busy.peek());
        assert!(*state.pane.peek() != Pane::Settings);
    });
}

/// The account goes while its form is open: Settings show instead.
#[tokio::test(flavor = "multi_thread")]
async fn removing_the_account_closes_its_form() {
    let fake = FakeCore::new().await;
    let mut second = fake.world.account.clone();
    second.id = AccountId::new();
    second.address = EmailAddress::parse("second@pulse.example").unwrap();
    fake.world.store.insert_account(&second).await.unwrap();
    let (mut app, _) = editing(&fake).await;
    fake.core
        .remove_account(fake.world.account.id)
        .await
        .unwrap();
    app.until("the settings", |html| {
        html.contains(EN.add_account) && !html.contains(EN.edit_account_title)
    })
    .await;
}
