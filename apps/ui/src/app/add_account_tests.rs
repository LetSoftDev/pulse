//! Adding an account over `FakeCore`: cancelling, trying again, and where
//! each failure shows.

use std::time::Duration;

use pulse_core::testing::{FakeAuthenticator, FakeCore, mail_servers};

use super::*;
use crate::app::harness::Harness;
use crate::i18n::EN;

const IN_BROWSER: BrowserSignIn = BrowserSignIn {
    gmail: true,
    outlook: true,
};

/// The app on the add-account screen, and its own copy of the state.
fn adding(fake: &FakeCore, provider: ProviderKind) -> (Harness, Adding) {
    let app = Harness::running(fake, true);
    let adding = app.act(|state| {
        let mut pane = state.pane;
        pane.set(Pane::AddAccount);
        let mut adding = Adding::new();
        adding.choose(provider, IN_BROWSER);
        adding.typed(Input::Address, fake.world.account.address.to_string());
        adding
    });
    (app, adding)
}

fn sign_in(app: &Harness, fake: &FakeCore, mut adding: Adding) {
    let pulse: Arc<dyn Pulse> = fake.core.clone();
    app.act(|state| {
        let account = if *adding.step.peek() == AddStep::OAuth {
            adding.oauth_account()
        } else {
            adding.password_account()
        };
        adding.start(&pulse, account.expect("a valid form"), state, &EN);
    });
}

/// Until `count` browser sign-ins wait for the user.
async fn until_waiting(app: &mut Harness, fake: &FakeCore, count: usize) {
    let auth = fake.world.auth.clone();
    app.until_state("the browser", |_| auth.waiting() == count)
        .await;
}

/// The user finishes signing in in the browser.
fn finish_in_browser(fake: &FakeCore) {
    let tokens = FakeAuthenticator::tokens("owner-pw", Some("refresh"), 3_600);
    fake.world.auth.push(Ok(tokens));
    fake.world.auth.leave_unanswered(false);
}

/// *Cancel* ends the wait without an error: finishing in the browser
/// afterwards adds nothing.
#[tokio::test(flavor = "multi_thread")]
async fn cancelling_the_browser_sign_in_is_not_an_error() {
    let fake = FakeCore::empty();
    fake.world.auth.leave_unanswered(true);
    let (mut app, mut adding) = adding(&fake, ProviderKind::Gmail);
    sign_in(&app, &fake, adding);
    until_waiting(&mut app, &fake, 1).await;
    assert!(app.act(|_| *adding.busy.peek()));

    app.act(|_| adding.give_up(&*fake.core));
    until_waiting(&mut app, &fake, 0).await;
    finish_in_browser(&fake);
    app.run_for(Duration::from_millis(50)).await;

    app.act(|_| {
        assert!(!*adding.busy.peek());
        assert!(adding.error.peek().is_none());
        assert_eq!(*adding.step.peek(), AddStep::OAuth);
    });
    assert!(fake.core.accounts().await.unwrap().is_empty());
    assert!(fake.world.secrets.is_empty());
}

/// *Back* right after *Continue*, before the sign-in began.
#[tokio::test(flavor = "multi_thread")]
async fn giving_up_at_once_opens_no_browser() {
    let fake = FakeCore::empty();
    let (mut app, mut adding) = adding(&fake, ProviderKind::Gmail);
    let pulse: Arc<dyn Pulse> = fake.core.clone();
    app.act(|state| {
        let account = adding.oauth_account().unwrap();
        adding.start(&pulse, account, state, &EN);
        adding.give_up(&*pulse);
    });
    app.run_for(Duration::from_millis(50)).await;
    assert_eq!(fake.world.auth.authorizations(), 0);
}

/// *Open browser again* replaces the first attempt: its end neither
/// stops the wait nor shows an error.
#[tokio::test(flavor = "multi_thread")]
async fn opening_the_browser_again_replaces_the_first_attempt() {
    let fake = FakeCore::empty();
    fake.world.auth.leave_unanswered(true);
    let (mut app, adding) = adding(&fake, ProviderKind::Gmail);
    sign_in(&app, &fake, adding);
    until_waiting(&mut app, &fake, 1).await;

    sign_in(&app, &fake, adding);
    let auth = fake.world.auth.clone();
    app.until_state("only the second wait", |_| {
        auth.authorizations() == 2 && auth.waiting() == 1
    })
    .await;
    app.act(|_| {
        assert!(*adding.busy.peek());
        assert!(adding.error.peek().is_none());
    });
    finish_in_browser(&fake);

    app.until_state("the chats", |state| *state.pane.peek() == Pane::Empty)
        .await;
    assert_eq!(fake.core.accounts().await.unwrap().len(), 1);
}

/// Leaving the screen gives up the sign-in: a later answer in the
/// browser must not add an account nobody waits for.
#[tokio::test(flavor = "multi_thread")]
async fn leaving_the_screen_gives_up_the_sign_in() {
    let fake = FakeCore::empty();
    fake.world.auth.leave_unanswered(true);
    let (mut app, _) = adding(&fake, ProviderKind::Gmail);
    app.until("the screen", |html| html.contains(EN.connect_title))
        .await;
    let mut form = AccountForm::for_provider(ProviderKind::Gmail);
    form.set(Input::Address, "anna@pulse.example".into());
    let account = oauth_account(&form).unwrap();
    let core = fake.core.clone();
    let waiting = tokio::spawn(async move { core.add_account(account).await });
    until_waiting(&mut app, &fake, 1).await;

    app.act(|state| {
        let mut pane = state.pane;
        pane.set(Pane::Empty);
    });
    until_waiting(&mut app, &fake, 0).await;

    assert!(matches!(waiting.await.unwrap(), Err(CoreError::Auth(_))));
}

/// The browser never showed Pulse a password: do not ask to check one.
#[tokio::test(flavor = "multi_thread")]
async fn a_refusal_in_the_browser_does_not_mention_a_password() {
    let fake = FakeCore::empty();
    fake.world
        .auth
        .push(Err(CoreError::Auth("access_denied".into())));
    let (mut app, adding) = adding(&fake, ProviderKind::Gmail);
    sign_in(&app, &fake, adding);
    app.until_state("the answer", |_| !*adding.busy.peek())
        .await;
    app.act(|_| {
        let shown = adding.error.peek().as_ref().map(|error| error.headline);
        assert_eq!(shown, Some(EN.error_browser_sign_in));
        assert!(adding.errors.peek().is_empty());
    });
}

/// With the servers open, a corrected address shows its own servers.
#[tokio::test(flavor = "multi_thread")]
async fn open_server_settings_follow_the_address() {
    let fake = FakeCore::empty();
    let (app, mut adding) = adding(&fake, ProviderKind::Generic);
    app.act(|_| {
        adding.form.write().suggest_servers();
        adding.show_servers.set(true);
        adding.typed(Input::Address, "anna@studio.example".into());
        assert_eq!(adding.form.peek().imap_host, "imap.studio.example");
    });
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_password_shows_at_the_password() {
    let fake = FakeCore::empty();
    let (mut app, mut adding) = adding(&fake, ProviderKind::Generic);
    app.act(|_| adding.typed(Input::Password, "wrong".into()));
    sign_in(&app, &fake, adding);
    app.until_state("the answer", |_| !*adding.busy.peek())
        .await;

    app.act(|_| {
        let refused = FieldErrors::from([(Field::Password, FieldError::Refused)]);
        assert_eq!(*adding.errors.peek(), refused);
        assert!(adding.error.peek().is_none());
        // Typing answers it.
        adding.typed(Input::Password, "w".into());
        assert!(adding.errors.peek().is_empty());
    });
}

/// The servers are only guessed from the address, so when they cannot be
/// reached the user gets to see and change them.
#[tokio::test(flavor = "multi_thread")]
async fn an_unreachable_server_opens_the_server_settings() {
    let fake = FakeCore::empty();
    fake.world.server.set_offline(true);
    let (mut app, mut adding) = adding(&fake, ProviderKind::Generic);
    app.act(|_| adding.typed(Input::Password, "owner-pw".into()));
    sign_in(&app, &fake, adding);
    app.until_state("the answer", |_| !*adding.busy.peek())
        .await;

    app.act(|_| {
        assert!(*adding.show_servers.peek());
        assert!(adding.error.peek().is_some());
        assert!(!adding.form.peek().imap_host.is_empty());
    });
}

/// The password is right (the incoming server took it): the user is told
/// about the outgoing server and sees its settings.
#[tokio::test(flavor = "multi_thread")]
async fn an_outgoing_server_that_refuses_opens_the_server_settings() {
    let fake = FakeCore::empty();
    let refusal = CoreError::Auth("refused".into());
    fake.world.server.set_smtp_error(Some(refusal));
    let (mut app, mut adding) = adding(&fake, ProviderKind::Generic);
    app.act(|_| adding.typed(Input::Password, "owner-pw".into()));
    sign_in(&app, &fake, adding);
    app.until_state("the answer", |_| !*adding.busy.peek())
        .await;

    app.act(|_| {
        assert!(*adding.show_servers.peek());
        assert!(adding.errors.peek().is_empty(), "not the password's fault");
        let shown = adding.error.peek().as_ref().map(|error| error.headline);
        assert_eq!(shown, Some(EN.error_outgoing_auth));
    });
}

/// The form of `fake`'s account with its password, and *Connect* pressed.
fn connect(app: &Harness, fake: &FakeCore, mut adding: Adding) {
    let pulse: Arc<dyn Pulse> = fake.core.clone();
    app.act(|state| {
        adding.typed(Input::Password, "owner-pw".into());
        adding.submit(&pulse, state, &EN);
    });
}

#[tokio::test(flavor = "multi_thread")]
async fn connect_uses_the_servers_the_domain_has() {
    let fake = FakeCore::empty();
    let domain = fake.world.account.address.domain();
    fake.finder.announce(domain, mail_servers(domain));
    let (mut app, adding) = adding(&fake, ProviderKind::Generic);
    connect(&app, &fake, adding);
    app.until_state("the chats", |state| *state.pane.peek() == Pane::Empty)
        .await;
    let added = fake.core.accounts().await.unwrap().remove(0);
    assert_eq!(added.account.imap.port, 143);
    assert_eq!(added.account.smtp.port, 587);
}

/// The password goes to another company only after the user saw which.
#[tokio::test(flavor = "multi_thread")]
async fn servers_of_another_company_wait_for_a_second_connect() {
    let fake = FakeCore::empty();
    let domain = fake.world.account.address.domain();
    fake.finder
        .announce(domain, mail_servers("hosting.example"));
    let (mut app, adding) = adding(&fake, ProviderKind::Generic);
    connect(&app, &fake, adding);
    app.until_state("the servers", |_| *adding.check_servers.peek())
        .await;
    app.act(|_| {
        assert!(!*adding.busy.peek());
        assert!(*adding.show_servers.peek());
        assert_eq!(adding.form.peek().imap_host, "imap.hosting.example");
    });
    assert!(fake.core.accounts().await.unwrap().is_empty());

    connect(&app, &fake, adding);
    app.until_state("the chats", |state| *state.pane.peek() == Pane::Empty)
        .await;
    assert_eq!(fake.core.accounts().await.unwrap().len(), 1);
    assert_eq!(fake.finder.asked(), 1);
}

/// *Back* during the search: what it finds later adds nothing.
#[tokio::test(flavor = "multi_thread")]
async fn giving_up_the_search_adds_nothing() {
    let fake = FakeCore::empty();
    fake.finder.hold(true);
    let (mut app, mut adding) = adding(&fake, ProviderKind::Generic);
    connect(&app, &fake, adding);
    let finder = fake.finder.clone();
    app.until_state("the search", |_| finder.asked() == 1).await;
    app.act(|_| {
        assert!(*adding.busy.peek());
        adding.give_up(&*fake.core);
    });
    fake.finder.hold(false);
    app.run_for(Duration::from_millis(50)).await;
    app.act(|_| assert!(!*adding.busy.peek()));
    assert!(fake.core.accounts().await.unwrap().is_empty());
}

/// Opening the settings shows the address's servers, not those of an
/// address changed meanwhile.
#[tokio::test(flavor = "multi_thread")]
async fn server_settings_find_the_servers_of_the_address() {
    let fake = FakeCore::empty();
    let domain = fake.world.account.address.domain();
    fake.finder.announce(domain, mail_servers(domain));
    fake.finder.hold(true);
    let (mut app, mut adding) = adding(&fake, ProviderKind::Generic);
    let pulse: Arc<dyn Pulse> = fake.core.clone();
    let finder = fake.finder.clone();
    app.act(|_| adding.toggle_servers(&pulse));
    app.until_state("the search", |_| finder.asked() == 1).await;
    app.act(|_| adding.typed(Input::Address, "anna@studio.example".into()));
    fake.finder.hold(false);
    app.run_for(Duration::from_millis(50)).await;
    app.act(|_| {
        assert_eq!(adding.form.peek().imap_host, "imap.studio.example");
        assert_eq!(adding.form.peek().imap_port, "993");
        adding.typed(Input::Address, fake.world.account.address.to_string());
        adding.toggle_servers(&pulse);
        adding.toggle_servers(&pulse);
    });
    app.until_state("the servers", |_| adding.form.peek().imap_port == "143")
        .await;
    app.act(|_| assert!(!*adding.check_servers.peek()));
}

/// A wrong port under closed settings would be an error nobody sees.
#[tokio::test(flavor = "multi_thread")]
async fn an_error_in_the_servers_opens_them() {
    let fake = FakeCore::empty();
    let (app, mut adding) = adding(&fake, ProviderKind::Generic);
    app.act(|_| {
        adding.typed(Input::Password, "owner-pw".into());
        adding.typed(Input::ImapPort, "0".into());
        assert!(adding.password_account().is_none());
        assert!(*adding.show_servers.peek());
    });
}

#[tokio::test(flavor = "multi_thread")]
async fn without_browser_sign_in_gmail_asks_for_a_password() {
    let fake = FakeCore::empty();
    let (app, mut adding) = adding(&fake, ProviderKind::Gmail);
    app.act(|_| {
        let none = BrowserSignIn {
            gmail: false,
            outlook: false,
        };
        adding.choose(ProviderKind::Gmail, none);
        assert_eq!(*adding.step.peek(), AddStep::Form);
    });
}
