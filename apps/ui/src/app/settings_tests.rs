//! The Settings pane over `FakeCore`: choices are saved and shown.

use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::model::{Category, LanguageSetting, NotificationContent, RemoteImages};
use pulse_core::testing::FakeCore;

use super::harness::Harness;
use super::settings;
use super::state::{AppState, Pane};
use crate::i18n::{EN, RU};
use crate::view::settings::{CACHE_CHOICES, SettingChange};

/// The app over `fake` with Settings open.
async fn settings_open(fake: &FakeCore) -> Harness {
    let mut app = Harness::running(fake, true);
    app.until("the chat list", |html| html.contains(EN.no_chats))
        .await;
    app.act(|state: AppState| {
        let mut pane = state.pane;
        pane.set(Pane::Settings);
    });
    app.until("settings", |html| html.contains(EN.notify_content))
        .await;
    app
}

#[tokio::test(flavor = "multi_thread")]
async fn notification_level_and_category_switches_are_saved() {
    let fake = FakeCore::new().await;
    let mut app = settings_open(&fake).await;
    let core = fake.core.clone();
    app.act(|state| {
        settings::save(
            core.clone(),
            state,
            SettingChange::Content(NotificationContent::SenderOnly),
        );
        settings::save(
            core,
            state,
            SettingChange::Notify(Category::Newsletter, false),
        );
    });
    app.until_core("both saved", || async {
        fake.core.settings().await.is_ok_and(|settings| {
            let notifications = settings.notifications;
            notifications.content == NotificationContent::SenderOnly
                && !notifications.newsletters
                && notifications.chats
                && notifications.other_mail
        })
    })
    .await;
    app.until("the switch off", |html| {
        html.split("<input")
            .filter(|input| input.contains(r#"role="switch""#))
            .filter(|input| {
                input
                    .split('>')
                    .next()
                    .unwrap_or_default()
                    .contains("checked")
            })
            .count()
            == 3
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lower_cache_limit_is_saved() {
    let fake = FakeCore::new().await;
    let mut app = settings_open(&fake).await;
    let core = fake.core.clone();
    app.act(|state| settings::save(core, state, SettingChange::CacheBytes(CACHE_CHOICES[0])));
    app.until_core("the limit saved", || async {
        fake.core
            .settings()
            .await
            .is_ok_and(|settings| settings.attachment_cache_bytes == CACHE_CHOICES[0])
    })
    .await;
    app.until("500 MB chosen", |html| {
        html.split("<option")
            .any(|option| option.contains("selected") && option.contains("500 MB"))
    })
    .await;
}

/// Lets the app work until the last notice title given to the platform
/// is `title`.
async fn until_notice_title(app: &mut Harness, title: &'static str) {
    let given = app.notice_texts.clone();
    app.until_core("the notice words", || {
        let last = given
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .last()
            .copied();
        async move { last == Some(title) }
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_platform_gets_the_notice_texts_of_the_language() {
    let fake = FakeCore::new().await;
    let mut app = settings_open(&fake).await;
    // The system language (English) at start.
    until_notice_title(&mut app, EN.notice_new_message).await;
    let core = fake.core.clone();
    app.act(|state| {
        settings::save(
            core,
            state,
            SettingChange::Language(LanguageSetting::Russian),
        );
    });
    until_notice_title(&mut app, RU.notice_new_message).await;
    app.until("the Russian app", |html| html.contains(r#"lang="ru""#))
        .await;
    assert_eq!(
        app.notice_titles(),
        [EN.notice_new_message, RU.notice_new_message],
        "once per language"
    );
}

/// Settings list the senders whose remote images load; *Remove* forgets
/// one without opening its mail.
#[tokio::test(flavor = "multi_thread")]
async fn a_remembered_image_sender_can_be_removed() {
    let fake = FakeCore::new().await;
    let chat = fake
        .seed_html(
            "s1@pulse.example",
            "news@shop.example",
            "Sale",
            "<p>Hi</p>",
            1_000,
        )
        .await;
    let page = fake.core.conversation_page(chat, None, 1).await;
    let message = page.unwrap()[0].message.id;
    fake.core
        .remember_sender_images(message, RemoteImages::Allowed)
        .await
        .unwrap();
    let mut app = Harness::running(&fake, true);
    app.act(|state: AppState| {
        let mut pane = state.pane;
        pane.set(Pane::Settings);
    });
    let remove = r#"aria-label="Remove news@shop.example""#;
    let html = app.until("the sender", |html| html.contains(remove)).await;
    assert!(html.contains(EN.image_senders_note), "{html}");

    let sender = fake.core.image_senders().await.unwrap().remove(0);
    let core = fake.core.clone();
    app.act(|state| settings::forget_sender(core, state, sender, &EN));

    app.until("the group gone", |html| {
        !html.contains(remove) && !html.contains(EN.image_senders_note)
    })
    .await;
    assert_eq!(fake.core.image_senders().await.unwrap(), []);
}
