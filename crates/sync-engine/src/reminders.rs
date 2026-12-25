//! Brings chats back when their reminder is due (ADR 0021).

use std::sync::Arc;

use pulse_core::services::ReminderService;
use tokio_util::sync::CancellationToken;

use crate::{SyncContext, notify};

/// Looks for due reminders at once (Pulse may not have run at their time)
/// and then every `reminder_check`, until cancelled. A steady look instead
/// of a timer for the next one: timers stand still while the computer
/// sleeps, and nothing has to tell this task about a new reminder.
pub(crate) async fn run(ctx: Arc<SyncContext>, cancel: CancellationToken) {
    let service = ReminderService::new(ctx.store.clone(), ctx.clock.clone(), ctx.events.clone());
    loop {
        match service.bring_back_due().await {
            Ok(back) => notify::reminders(&ctx, &back).await,
            Err(error) => tracing::warn!(?error, "reminders could not be read"),
        }
        tokio::select! {
            () = cancel.cancelled() => return,
            () = tokio::time::sleep(ctx.settings.reminder_check) => {}
        }
    }
}
