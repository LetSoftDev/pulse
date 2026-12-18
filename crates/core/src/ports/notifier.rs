//! Desktop notifications (spec §2.2).

use async_trait::async_trait;

use crate::CoreResult;
use crate::model::Notice;

/// Shows notices to the user. Implemented by `pulse-notifications` and by
/// [`RecordingNotifier`](crate::testing::RecordingNotifier) in tests.
#[async_trait]
pub trait Notifier: Send + Sync {
    /// Hands `notice` to the system and returns without waiting for it to
    /// be shown. An error is the caller's to log and drop: a notice must
    /// never hold up sync or sending.
    async fn notify(&self, notice: Notice) -> CoreResult<()>;
}
