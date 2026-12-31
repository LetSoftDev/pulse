//! What the user does with a notification (ADR 0032): a click opens its
//! conversation in the window, a button works without it. The buttons are
//! carried out here, not by the UI: WebKit slows a page nobody sees, and the
//! UI waits for its page (ADR 0030).

use std::sync::Arc;

use pulse_core::ConversationId;
use pulse_core::facade::Pulse;
use pulse_core::ports::Clock;
use pulse_runtime::{NoticeAction, NoticeResponse, OnNoticeResponse};
use pulse_ui::app::{DraftKeeper, NoticeClicks};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinSet;

/// Buttons pressed and not carried out yet.
pub type Pressed = mpsc::UnboundedReceiver<(ConversationId, NoticeAction)>;

/// Where the notifier reports responses, where the UI reads the clicks, and
/// where [`carry_out`] reads the buttons. Both are kept until somebody reads
/// them, so the response that started Pulse is not lost: of the clicks the
/// last one, of the buttons every one.
pub fn channels() -> (OnNoticeResponse, NoticeClicks, Pressed) {
    let (clicked, clicks) = watch::channel(None);
    let (press, pressed) = mpsc::unbounded_channel();
    let on_response = Arc::new(move |response| match response {
        NoticeResponse::Open(conversation) => {
            clicked.send_replace(conversation);
        }
        NoticeResponse::Act(conversation, action) => {
            // Fails only once Pulse quits.
            let _ = press.send((conversation, action));
        }
    });
    (on_response, clicks, pressed)
}

/// Starts [`carry_out`] on Pulse's own runtime: the window may be closed. A
/// wipe ends it.
#[cfg(target_os = "macos")]
pub fn start(
    runtime: &pulse_runtime::PulseRuntime,
    pressed: Pressed,
    drafts: &DraftKeeper,
) -> tokio::task::AbortHandle {
    let clock = Arc::new(pulse_runtime::SystemClock);
    let work = carry_out(pressed, runtime.pulse(), drafts.clone(), clock);
    runtime.handle().spawn(work).abort_handle()
}

/// Carries out the buttons `pressed`, one after the other, for as long as
/// Pulse runs. A reply that did not go out is kept in its chat's draft; the
/// next button does not wait for that. Ends with all of it if it is aborted.
async fn carry_out(
    mut pressed: Pressed,
    pulse: Arc<dyn Pulse>,
    drafts: DraftKeeper,
    clock: Arc<dyn Clock>,
) {
    let mut returning = JoinSet::new();
    while let Some((conversation, action)) = pressed.recv().await {
        while returning.try_join_next().is_some() {}
        let done = match action {
            NoticeAction::Reply(text) => match pulse.reply(conversation, text.clone()).await {
                Err(error) => {
                    tracing::warn!(?error, "a reply from a notification was not sent");
                    let (pulse, drafts, now) = (pulse.clone(), drafts.clone(), clock.now());
                    returning.spawn(async move {
                        let kept = drafts.append(&*pulse, conversation, text, now).await;
                        if let Err(error) = kept {
                            tracing::warn!(?error, "nor could it be kept as a draft");
                        }
                    });
                    Ok(())
                }
                sent => sent,
            },
            // Shown before the lock closed. A reply is refused by the core and
            // kept like any other that did not go out.
            _ if pulse.app_lock().locked => {
                tracing::info!("Pulse is locked: a notification's button did nothing");
                Ok(())
            }
            NoticeAction::MarkRead => pulse.mark_read(conversation).await,
            NoticeAction::Archive => pulse.archive(conversation).await,
        };
        if let Err(error) = done {
            tracing::warn!(?error, "a notification's button did nothing");
        }
    }
    returning.join_all().await;
}

#[cfg(test)]
mod tests {
    use pulse_core::ports::MessageRepo;
    use pulse_core::testing::FakeCore;

    use super::*;

    const ANNA: &str = "anna@pulse.example";

    /// Reports `responses` before anybody listens, then carries them out.
    async fn respond(fake: &FakeCore, responses: Vec<NoticeResponse>) -> DraftKeeper {
        let (on_response, _clicks, pressed) = channels();
        for response in responses {
            on_response(response);
        }
        drop(on_response);
        let drafts = DraftKeeper::default();
        let clock = fake.world.clock.clone();
        carry_out(pressed, fake.core.clone(), drafts.clone(), clock).await;
        drafts
    }

    #[test]
    fn a_click_is_for_the_window_and_the_last_one_waits() {
        let (on_response, clicks, mut pressed) = channels();
        let chat = ConversationId::new();
        on_response(NoticeResponse::Open(None));
        on_response(NoticeResponse::Open(Some(chat)));
        assert_eq!(*clicks.borrow(), Some(chat));
        assert!(pressed.try_recv().is_err());
    }

    #[tokio::test]
    async fn every_button_pressed_before_pulse_was_ready_is_carried_out() {
        let fake = FakeCore::new().await;
        let anna = fake
            .seed_incoming("a@pulse.example", ANNA, "At noon?", 1_000)
            .await;
        let boris = fake
            .seed_incoming("b@pulse.example", "boris@pulse.example", "Hi", 1_000)
            .await;
        let dana = fake
            .seed_incoming("d@pulse.example", "dana@pulse.example", "Hi", 1_000)
            .await;
        respond(
            &fake,
            vec![
                NoticeResponse::Act(anna, NoticeAction::Reply("Yes".into())),
                NoticeResponse::Act(boris, NoticeAction::MarkRead),
                NoticeResponse::Act(dana, NoticeAction::Archive),
            ],
        )
        .await;
        let page = fake.world.store.messages_page(anna, None, 1).await;
        assert_eq!(page.unwrap()[0].body_text, "Yes");
        assert_eq!(fake.core.chat(boris).await.unwrap().unread_count, 0);
        assert!(fake.core.chat(dana).await.unwrap().archived);
    }

    #[tokio::test]
    async fn a_reply_that_is_held_back_is_kept_in_the_draft() {
        let fake = FakeCore::new().await;
        let anna = fake
            .seed_incoming("a@pulse.example", ANNA, "At noon?", 1_000)
            .await;
        let account = fake.world.account.id;
        fake.core.enable_encryption(account).await.unwrap();
        let closed = pulse_core::model::Lock::Closed;
        fake.core.set_lock(anna, closed).await.unwrap();
        let gone = ConversationId::new();
        respond(
            &fake,
            vec![
                // The next button works all the same.
                NoticeResponse::Act(gone, NoticeAction::Reply("Lost".into())),
                NoticeResponse::Act(anna, NoticeAction::Reply("Yes".into())),
            ],
        )
        .await;
        let draft = fake.core.draft(anna).await.unwrap().unwrap();
        assert_eq!(draft.body_text, "Yes");
    }

    #[tokio::test]
    async fn while_pulse_is_locked_the_buttons_do_nothing_and_a_reply_is_kept() {
        let fake = FakeCore::new().await;
        let anna = fake
            .seed_incoming("a@pulse.example", ANNA, "At noon?", 1_000)
            .await;
        fake.set_auto_lock(pulse_core::model::AutoLock::Hour).await;
        fake.core.lock_app().await.unwrap();
        respond(
            &fake,
            vec![
                NoticeResponse::Act(anna, NoticeAction::MarkRead),
                NoticeResponse::Act(anna, NoticeAction::Archive),
                NoticeResponse::Act(anna, NoticeAction::Reply("Yes".into())),
            ],
        )
        .await;
        let chat = fake.core.chat(anna).await.unwrap();
        assert!(chat.unread_count == 1 && !chat.archived);
        let page = fake.world.store.messages_page(anna, None, 9).await.unwrap();
        assert_eq!(page.len(), 1, "nothing went out");
        let draft = fake.core.draft(anna).await.unwrap().unwrap();
        assert_eq!(draft.body_text, "Yes");
        assert_eq!(fake.notifier.notices().len(), 1, "the user is told");
    }

    /// The page of a closed window stands still, and what it holds with it.
    #[tokio::test]
    async fn a_draft_in_use_holds_up_no_other_button() {
        let fake = FakeCore::new().await;
        let anna = fake
            .seed_incoming("a@pulse.example", ANNA, "At noon?", 1_000)
            .await;
        let (on_response, _clicks, pressed) = channels();
        let drafts = DraftKeeper::default();
        let _held = drafts.lock().lock_owned().await;
        let clock = fake.world.clock.clone();
        let work = carry_out(pressed, fake.core.clone(), drafts.clone(), clock);
        let work = tokio::spawn(work);
        let gone = ConversationId::new();
        on_response(NoticeResponse::Act(gone, NoticeAction::Reply("Yes".into())));
        on_response(NoticeResponse::Act(anna, NoticeAction::MarkRead));
        for _ in 0..1_000 {
            if fake.core.chat(anna).await.unwrap().unread_count == 0 {
                work.abort();
                return;
            }
            tokio::task::yield_now().await;
        }
        panic!("the chat is still unread");
    }
}
