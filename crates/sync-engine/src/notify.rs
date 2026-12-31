//! Desktop notices from the workers (M2.4 plan, decisions 6 and 7):
//! `NoticeService` decides; a failure is logged and dropped, never
//! holding up sync or sending.

use pulse_core::model::OutboxJob;
use pulse_core::services::NoticeService;
use pulse_core::{ConversationId, MessageId};

use crate::SyncContext;

/// Notifies for `messages`, just stored from mail that arrived.
pub(crate) async fn new_mail(ctx: &SyncContext, messages: &[MessageId]) {
    if messages.is_empty() {
        return;
    }
    if let Err(error) = service(ctx).new_mail(messages).await {
        tracing::debug!(?error, "new-mail notice not shown");
    }
}

/// Notifies about `chats`, whose reminders just came.
pub(crate) async fn reminders(ctx: &SyncContext, chats: &[ConversationId]) {
    if let Err(error) = service(ctx).reminders(chats).await {
        tracing::debug!(?error, "reminder notice not shown");
    }
}

/// Notifies if `job` just became `Failed` or `Uncertain`.
pub(crate) async fn send_problem(ctx: &SyncContext, job: &OutboxJob) {
    if let Err(error) = service(ctx).send_problem(job).await {
        tracing::debug!(job = ?job.id, ?error, "send-problem notice not shown");
    }
}

fn service(ctx: &SyncContext) -> NoticeService {
    NoticeService::new(
        ctx.store.clone(),
        ctx.notifier.clone(),
        ctx.address_book.clone(),
        ctx.app_lock.clone(),
    )
}
