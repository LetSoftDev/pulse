//! Platforms without a desktop build yet (Linux, Windows): notices are
//! dropped.

use async_trait::async_trait;
use pulse_core::CoreResult;
use pulse_core::model::Notice;
use pulse_core::ports::Notifier;

use crate::NoticeTexts;

/// Drops every notice: this platform has no desktop build in this
/// iteration.
pub struct DesktopNotifier;

impl DesktopNotifier {
    /// A notifier that drops notices.
    #[must_use]
    pub fn new(texts: NoticeTexts) -> Self {
        drop(texts);
        Self
    }
}

#[async_trait]
impl Notifier for DesktopNotifier {
    async fn notify(&self, notice: Notice) -> CoreResult<()> {
        drop(notice);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn notices_are_dropped() {
        let notifier = DesktopNotifier::new(NoticeTexts::english());
        notifier
            .notify(Notice::NewMessages { count: 2 })
            .await
            .unwrap();
    }
}
