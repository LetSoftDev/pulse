//! Chats come back when their reminder is due (ADR 0021).

// Integration tests are test code: a panic is the failure report.
#![allow(clippy::unwrap_used, missing_docs)]

mod support;

use std::time::Duration;

use pulse_core::ConversationId;
use pulse_core::events::EventBus;
use pulse_core::model::{Notice, ProviderKind};
use pulse_core::ports::ConversationRepo;
use pulse_core::services::ReminderService;
use pulse_core::testing::FakeMimeCodec;
use pulse_core::testing::fixtures::{OWNER, mailbox};
use pulse_sync::Supervisor;

use support::{DAY, Harness, PEER, START, eventually};

/// Anna's chat, put away for `time` from now.
async fn reminded(h: &Harness, time: Duration) -> ConversationId {
    let peer = mailbox(PEER, None);
    let chat = h.store.open_direct(h.account.id, &peer, START).await;
    let chat = chat.unwrap().id;
    let service = ReminderService::new(h.store.clone(), h.clock.clone(), EventBus::default());
    let at = h.clock.now_for_tests().plus(time);
    service.remind(chat, at).await.unwrap();
    chat
}

fn notice(conversation: ConversationId) -> Notice {
    Notice::Reminder {
        conversation,
        no_reply: false,
        person: None,
        text: None,
    }
}

async fn is_away(h: &Harness, chat: ConversationId) -> bool {
    h.store.conversation(chat).await.unwrap().archived
}

#[tokio::test(start_paused = true)]
async fn a_chat_comes_back_in_time_with_one_notice() {
    let h = Harness::new(ProviderKind::Generic).await;
    // No account runs: a reminder needs no connection.
    let supervisor = Supervisor::start(h.ctx.clone());
    let chat = reminded(&h, DAY).await;

    tokio::time::sleep(DAY.checked_sub(Duration::from_secs(1)).unwrap()).await;
    assert!(is_away(&h, chat).await);
    assert!(h.notices.notices().is_empty());

    tokio::time::sleep(h.ctx.settings.reminder_check + Duration::from_secs(1)).await;
    assert!(!is_away(&h, chat).await);
    tokio::time::sleep(DAY).await;
    assert_eq!(h.notices.notices(), [notice(chat)]);
    supervisor.shutdown().await;
}

/// The time passed while Pulse did not run.
#[tokio::test(start_paused = true)]
async fn an_overdue_reminder_comes_soon_after_the_start() {
    let h = Harness::new(ProviderKind::Generic).await;
    let chat = reminded(&h, Duration::from_secs(60)).await;
    h.sleep_computer(DAY);
    let supervisor = Supervisor::start(h.ctx.clone());
    tokio::time::sleep(h.ctx.settings.reminder_check + Duration::from_secs(1)).await;
    assert!(!is_away(&h, chat).await);
    supervisor.shutdown().await;
}

/// Timers stand still while the computer sleeps, the clock does not.
#[tokio::test(start_paused = true)]
async fn a_reminder_due_during_a_sleep_comes_on_waking() {
    let h = Harness::new(ProviderKind::Generic).await;
    let supervisor = Supervisor::start(h.ctx.clone());
    let chat = reminded(&h, DAY).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    h.sleep_computer(DAY);
    eventually("notified", || async {
        h.notices.notices() == [notice(chat)]
    })
    .await;
    supervisor.shutdown().await;
}

/// The answer came while Pulse was closed: it brings the chat back, and
/// nobody is told that there was none.
#[tokio::test(start_paused = true)]
async fn an_answer_found_at_the_start_comes_before_the_reminder() {
    let h = Harness::new(ProviderKind::Generic).await;
    let chat = reminded(&h, DAY / 2).await;
    h.sleep_computer(DAY);
    let answered = START.plus(DAY / 4).as_millis();
    let raw = FakeMimeCodec::mail("a1@pulse.example", PEER, &[OWNER], answered);
    h.deliver_raw("INBOX", raw, DAY / 4 * 3);
    let supervisor = h.start().await;
    tokio::time::sleep(h.ctx.settings.reminder_check * 3).await;
    let back = h.store.conversation(chat).await.unwrap();
    assert!(!back.archived);
    assert_eq!(back.reminder, None);
    let notices = h.notices.notices();
    let reminded = |notice: &Notice| matches!(notice, Notice::Reminder { .. });
    assert!(!notices.iter().any(reminded), "{notices:?}");
    supervisor.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn no_reminder_comes_after_the_shutdown() {
    let h = Harness::new(ProviderKind::Generic).await;
    let supervisor = Supervisor::start(h.ctx.clone());
    let chat = reminded(&h, Duration::from_secs(60)).await;
    supervisor.shutdown().await;
    tokio::time::sleep(DAY).await;
    assert!(is_away(&h, chat).await);
}
