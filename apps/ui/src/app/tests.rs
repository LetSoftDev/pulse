//! The containers over `FakeCore`: the app as a user drives it, headless.

use std::sync::Arc;

use std::time::Duration;

use dioxus::prelude::*;
use pulse_core::ConversationId;
use pulse_core::facade::Pulse;
use pulse_core::model::{Accent, DarkTheme, LanguageSetting, LightTheme, OwnMessages, Rgb, Theme};
use pulse_core::testing::{FakeCore, WorkerCall};

use super::composer::{Change, Owner};
use super::env::Launch;
use super::harness::{Harness, Saved};
use super::{AppState, chats, composer, files, settings};
use crate::i18n::EN;
use crate::screens::StartProblem;
use crate::view::settings::SettingChange;

fn pulse(fake: &FakeCore) -> Arc<dyn Pulse> {
    fake.core.clone()
}

/// Opens conversation `id` and waits until its draft and its
/// lock are loaded: a message can be sent.
pub(super) async fn open_with_composer(app: &mut Harness, id: ConversationId) {
    app.act(|state| chats::open(state, id));
    app.until_state("the composer", |state: AppState| {
        state.composer.peek().is_for(id) && state.lock.peek().is_some()
    })
    .await;
}

/// The stored draft text of `id`, if any.
pub(super) async fn draft_text(fake: &FakeCore, id: ConversationId) -> Option<String> {
    fake.core
        .draft(id)
        .await
        .ok()
        .flatten()
        .map(|draft| draft.body_text)
}

/// Types `text` into the open composer, as the text field does.
pub(super) fn type_text(app: &Harness, owner: Owner, text: &str) {
    let env = app.env();
    app.act(|state| composer::edit_draft(&env, owner, state, Change::Text(text.into())));
}

/// Two conversations with Anna and Boris, and the account.
pub(super) async fn two_chats(fake: &FakeCore) -> (Owner, ConversationId) {
    let anna = fake
        .seed_incoming(
            "m1@pulse.example",
            "anna@pulse.example",
            "Hi from Anna",
            1_000,
        )
        .await;
    let boris = fake
        .seed_incoming(
            "m2@pulse.example",
            "boris@pulse.example",
            "Hi from Boris",
            2_000,
        )
        .await;
    let account = fake.core.chat(anna).await.map(|chat| chat.account_id);
    let account = account.unwrap_or_else(|error| panic!("{error:?}"));
    ((anna, account), boris)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_start_problem_shows_its_screen() {
    let launch = Launch::Failed {
        problem: StartProblem::KeychainUnavailable,
        system_locale: Some("ru-RU".into()),
        quit: Arc::new(|| {}),
    };
    let mut app = Harness::launch(launch, Saved::default(), true);
    let html = app
        .until("the start error", |html| html.contains("связке ключей"))
        .await;
    assert!(html.contains(r#"lang="ru""#), "{html}");
}

#[tokio::test(flavor = "multi_thread")]
async fn no_accounts_shows_welcome() {
    let fake = FakeCore::empty();
    let mut app = Harness::running(&fake, true);
    app.until("welcome", |html| html.contains(EN.connect_email))
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn chats_are_listed_after_mail_arrives() {
    let fake = FakeCore::new().await;
    let mut app = Harness::running(&fake, true);
    app.until("the empty list", |html| html.contains(EN.no_chats))
        .await;
    fake.seed_incoming(
        "m1@pulse.example",
        "anna@pulse.example",
        "Hi from Anna",
        1_000,
    )
    .await;
    app.until("the new chat", |html| html.contains("Hi from Anna"))
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn opening_a_conversation_marks_it_read() {
    let fake = FakeCore::new().await;
    let id = fake
        .seed_incoming(
            "m1@pulse.example",
            "anna@pulse.example",
            "Hi from Anna",
            1_000,
        )
        .await;
    let mut app = Harness::running(&fake, true);
    app.until("the chat", |html| html.contains("Hi from Anna"))
        .await;
    app.act(|state| chats::open(state, id));
    app.until("the conversation", |html| html.contains(r#"role="log""#))
        .await;
    let core = pulse(&fake);
    app.until_core("read", || {
        let core = core.clone();
        async move { core.chat(id).await.is_ok_and(|chat| chat.unread_count == 0) }
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn not_marked_read_while_the_window_is_in_the_background() {
    let fake = FakeCore::new().await;
    let id = fake
        .seed_incoming(
            "m1@pulse.example",
            "anna@pulse.example",
            "Hi from Anna",
            1_000,
        )
        .await;
    let mut app = Harness::running(&fake, false);
    app.until("the chat", |html| html.contains("Hi from Anna"))
        .await;
    app.act(|state| chats::open(state, id));
    app.until("the conversation", |html| html.contains(r#"role="log""#))
        .await;
    for _ in 0..10 {
        let _ = app.until("a round", |_| true).await;
    }
    assert_eq!(
        fake.core.chat(id).await.map(|chat| chat.unread_count).ok(),
        Some(1)
    );
    let mut focus = app.focus;
    app.act(|_| focus.set(true));
    let core = pulse(&fake);
    app.until_core("read once focused", || {
        let core = core.clone();
        async move { core.chat(id).await.is_ok_and(|chat| chat.unread_count == 0) }
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn sending_from_the_composer_queues_the_message() {
    let fake = FakeCore::new().await;
    let id = fake
        .seed_incoming(
            "m1@pulse.example",
            "anna@pulse.example",
            "Hi from Anna",
            1_000,
        )
        .await;
    let mut app = Harness::running(&fake, true);
    app.until("the chat", |html| html.contains("Hi from Anna"))
        .await;
    app.act(|state| chats::open(state, id));
    app.until("the conversation", |html| html.contains(r#"role="log""#))
        .await;
    open_with_composer(&mut app, id).await;
    let env = app.env();
    app.act(|state| {
        assert!(composer::apply(
            state,
            id,
            Change::Text("See you at ten".into())
        ));
        spawn(composer::send(env, id, None, state, &EN));
    });
    let html = app
        .until("the sent bubble", |html| {
            html.contains("See you at ten") && html.contains(EN.status_sending)
        })
        .await;
    assert!(
        html.contains("disabled"),
        "the emptied composer cannot send"
    );
    assert!(fake.workers.calls().contains(&WorkerCall::WakeOutbox));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_theme_setting_is_saved_and_applied() {
    let fake = FakeCore::new().await;
    let mut app = Harness::running(&fake, true);
    app.until("the system theme", |html| {
        html.contains(r#"data-theme="system""#)
    })
    .await;
    let core = pulse(&fake);
    app.act(|state| {
        spawn(settings::change(core, state, |settings| {
            settings.theme = Theme::Dark
        }))
    });
    app.until("the dark app", |html| html.contains(r#"data-theme="dark""#))
        .await;
    assert_eq!(
        fake.core.settings().await.map(|s| s.theme).ok(),
        Some(Theme::Dark)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_chosen_colours_are_applied_at_once() {
    let fake = FakeCore::new().await;
    let mut app = Harness::running(&fake, true);
    let default = r#"data-light="classic" data-dark="graphite" data-accent="blue""#;
    app.until("the default colours", |html| html.contains(default))
        .await;
    let core = pulse(&fake);
    app.act(|state| {
        spawn(settings::change(core, state, |settings| {
            SettingChange::LightTheme(LightTheme::Sky).apply(settings);
            SettingChange::DarkTheme(DarkTheme::Ink).apply(settings);
            SettingChange::Accent(Accent::Plum).apply(settings);
        }))
    });
    let chosen = r#"data-light="sky" data-dark="ink" data-accent="plum""#;
    app.until("the chosen colours", |html| html.contains(chosen))
        .await;
    let (core, own) = (pulse(&fake), Rgb::new(1, 2, 3));
    app.act(|state| {
        spawn(settings::change(core, state, move |settings| {
            SettingChange::OwnAccent(own, OwnMessages::Plain(own)).apply(settings);
        }))
    });
    let chosen = format!(r#"data-accent="own" data-messages="white-text" style="--pick: {own};"#);
    app.until("the own colour", |html| html.contains(&chosen))
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn two_quick_settings_changes_both_land() {
    let fake = FakeCore::new().await;
    // Each settings read lets the other change run, as a database would.
    fake.world.store.yield_after_settings_reads(true);
    let mut app = Harness::running(&fake, true);
    let (theme, language) = (pulse(&fake), pulse(&fake));
    app.act(|state| {
        spawn(async move {
            let dark = settings::change(theme, state, |settings| settings.theme = Theme::Dark);
            let russian = settings::change(language, state, |settings| {
                settings.language = LanguageSetting::Russian;
            });
            futures_util::future::join(dark, russian).await;
        })
    });
    app.until_core("both changes saved", || async {
        fake.core.settings().await.is_ok_and(|settings| {
            settings.theme == Theme::Dark && settings.language == LanguageSetting::Russian
        })
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_saved_file_is_written_through_the_platform() {
    let fake = FakeCore::new().await;
    let (id, file) = fake
        .seed_with_attachment("f1@pulse.example", b"%PDF-1.7")
        .await;
    let mut app = Harness::running(&fake, true);
    app.act(|state| chats::open(state, id));
    app.until("the conversation", |html| html.contains("plan.pdf"))
        .await;
    let core = pulse(&fake);
    let save = app.env().platform.save_download;
    app.act(|state| {
        spawn(files::save_attachment(
            core,
            save,
            file,
            "plan.pdf".into(),
            state,
            &EN,
        ))
    });
    app.until("the notice", |html| {
        html.contains("Saved to Downloads as plan.pdf")
    })
    .await;
    let saved = app
        .saved
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    assert_eq!(saved, [("plan.pdf".to_owned(), b"%PDF-1.7".to_vec())]);
}

#[tokio::test(flavor = "multi_thread")]
async fn typing_is_saved_after_a_pause() {
    let fake = FakeCore::new().await;
    let (anna, _) = two_chats(&fake).await;
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, anna.0).await;
    type_text(&app, anna, "Draft one");
    type_text(&app, anna, "Draft one, two");
    app.until_core("the autosave", || async {
        draft_text(&fake, anna.0).await.is_some()
    })
    .await;
    assert_eq!(
        draft_text(&fake, anna.0).await.as_deref(),
        Some("Draft one, two")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_draft_is_saved_when_leaving_and_stays_in_its_chat() {
    let fake = FakeCore::new().await;
    let (anna, boris) = two_chats(&fake).await;
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, anna.0).await;
    app.act(|state| composer::apply(state, anna.0, Change::Text("For Anna".into())));
    app.act(|state| chats::open(state, boris));
    let html = app
        .until("Boris's chat", |html| {
            html.contains(r#"role="log""#) && html.contains("Hi from Boris")
        })
        .await;
    assert!(!html.contains("For Anna"), "{html}");
    app.until_core("Anna's draft", || async {
        draft_text(&fake, anna.0).await.as_deref() == Some("For Anna")
    })
    .await;
    app.act(|state| chats::open(state, anna.0));
    app.run_for(Duration::from_millis(300)).await;
    assert_eq!(
        draft_text(&fake, boris).await,
        None,
        "Anna's text never lands in Boris's draft"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_send_while_an_autosave_waits_leaves_no_draft() {
    let fake = FakeCore::new().await;
    let (anna, _) = two_chats(&fake).await;
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, anna.0).await;
    type_text(&app, anna, "Sent at once");
    let env = app.env();
    app.act(|state| spawn(composer::send(env, anna.0, None, state, &EN)));
    app.until("the sent bubble", |html| {
        html.contains("Sent at once") && html.contains(EN.status_sending)
    })
    .await;
    // Past the autosave's pause: it must not bring the sent text back.
    app.run_for(Duration::from_millis(1_200)).await;
    assert_eq!(draft_text(&fake, anna.0).await, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn leaving_during_a_send_queues_it_and_keeps_no_draft() {
    let fake = FakeCore::new().await;
    let (anna, boris) = two_chats(&fake).await;
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, anna.0).await;
    app.act(|state| composer::apply(state, anna.0, Change::Text("Sent, then away".into())));
    let env = app.env();
    app.act(|state| spawn(composer::send(env, anna.0, None, state, &EN)));
    app.act(|state| chats::open(state, boris));
    let core = pulse(&fake);
    app.until_core("the queued message", || {
        let core = core.clone();
        async move {
            core.conversation_page(anna.0, None, 10)
                .await
                .is_ok_and(|page| {
                    page.iter()
                        .any(|view| view.message.body_text.contains("Sent, then away"))
                })
        }
    })
    .await;
    app.run_for(Duration::from_millis(300)).await;
    assert_eq!(draft_text(&fake, anna.0).await, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn search_lists_the_matching_chats() {
    let fake = FakeCore::new().await;
    two_chats(&fake).await;
    let mut app = Harness::running(&fake, true);
    app.until("both chats", |html| {
        html.contains("Hi from Anna") && html.contains("Hi from Boris")
    })
    .await;
    app.act(|state| {
        let mut search = state.search;
        search.set("Boris".into());
    });
    // Results come while sync keeps refreshing the list (every 50 ms,
    // faster than the typing pause).
    let only_boris = |html: &str| html.contains("Hi from Boris") && !html.contains("Hi from Anna");
    let mut found = false;
    for _ in 0..40 {
        app.act(|state| {
            let mut chats = state.chats;
            chats += 1;
        });
        tokio::time::sleep(Duration::from_millis(50)).await;
        if only_boris(&app.until("a round", |_| true).await) {
            found = true;
            break;
        }
    }
    let html = app.until("a round", |_| true).await;
    assert!(
        found,
        "search results never showed during refreshes: {html}"
    );
}

/// The dot on the *Chats* tab: there while a chat is unread, whichever
/// category is shown (P09).
#[tokio::test(flavor = "multi_thread")]
async fn an_unread_chat_puts_a_dot_on_the_chats_tab() {
    let fake = FakeCore::new().await;
    let id = fake
        .seed_incoming("m1@pulse.example", "anna@pulse.example", "Hi", 1_000)
        .await;
    let mut app = Harness::running(&fake, true);
    app.until("the dot", |html| html.contains(r#"class="tab-dot""#))
        .await;
    app.act(|state| chats::open(state, id));
    app.until("no dot once read", |html| {
        !html.contains(r#"class="tab-dot""#)
    })
    .await;
}
