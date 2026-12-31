//! Platforms without a desktop build yet (Linux, Windows): notices are
//! dropped.

use async_trait::async_trait;
use pulse_core::model::Notice;
use pulse_core::ports::Notifier;
use pulse_core::{ConversationId, CoreResult};

use crate::{OnNoticeResponse, SharedNoticeTexts};

/// Drops every notice: this platform has no desktop build in this
/// iteration.
pub struct DesktopNotifier;

impl DesktopNotifier {
    /// A notifier that drops notices, so no click is ever reported.
    #[must_use]
    pub fn new(texts: SharedNoticeTexts, on_response: OnNoticeResponse) -> Self {
        drop((texts, on_response));
        Self
    }
}

#[async_trait]
impl Notifier for DesktopNotifier {
    async fn notify(&self, notice: Notice) -> CoreResult<()> {
        drop(notice);
        Ok(())
    }

    /// Nothing was shown, so nothing is withdrawn.
    async fn withdraw(&self, _conversations: &[ConversationId]) -> CoreResult<()> {
        Ok(())
    }

    /// Nothing was shown, so nothing is withdrawn.
    async fn withdraw_all(&self) -> CoreResult<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::NoticeTexts;

    #[tokio::test]
    async fn notices_are_dropped() {
        let texts = SharedNoticeTexts::new(NoticeTexts::english());
        let notifier = DesktopNotifier::new(texts, Arc::new(|_| {}));
        notifier
            .notify(Notice::NewMessages { count: 2 })
            .await
            .unwrap();
        notifier.withdraw(&[ConversationId::new()]).await.unwrap();
        notifier.withdraw_all().await.unwrap();
    }
}
