//! The Settings pane over `FakeCore`: choices are saved and shown.

use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::model::{Category, NotificationContent};
use pulse_core::testing::FakeCore;

use super::harness::Harness;
use super::settings;
use super::state::{AppState, Pane};
use crate::i18n::EN;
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
            == 2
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
