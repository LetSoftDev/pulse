//! Brings chats back when their reminder is due (ADR 0021).

use std::sync::Arc;

use pulse_core::services::ReminderService;
use tokio_util::sync::CancellationToken;

use crate::{SyncContext, notify};

/// Looks for due reminders every `reminder_check`, until cancelled. A
/// steady look instead of a timer for the next one: timers stand still while
/// the computer sleeps, and nothing has to tell this task about a new
/// reminder.
///
/// After the start and after a sleep, sync first gets one `reminder_check`:
/// an answer that arrived meanwhile ends its reminder, and saying "no reply"
/// just before it is stored would be wrong.
pub(crate) async fn run(ctx: Arc<SyncContext>, cancel: CancellationToken) {
    let service = ReminderService::new(ctx.store.clone(), ctx.clock.clone(), ctx.events.clone());
    let check = ctx.settings.reminder_check;
    let mut failing = false;
    loop {
        let before = ctx.clock.now();
        tokio::select! {
            () = cancel.cancelled() => return,
            () = tokio::time::sleep(check) => {}
        }
        if ctx.clock.now().duration_since(before) > check * 2 {
            // The computer slept.
            continue;
        }
        match service.bring_back_due().await {
            Ok(back) => {
                failing = false;
                notify::reminders(&ctx, &back).await;
            }
            // Said once, not at every look.
            Err(error) if !failing => {
                failing = true;
                tracing::warn!(?error, "reminders could not be read");
            }
            Err(_) => {}
        }
    }
}
