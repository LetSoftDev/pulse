//! macOS: the UserNotifications framework (ADR 0010).
//!
//! The framework works only in an app bundle: outside one (`cargo run`,
//! tests) `currentNotificationCenter` raises an Objective-C exception that
//! aborts the process, so nothing here calls it unless the process is a
//! bundle.

use async_trait::async_trait;
use block2::RcBlock;
use objc2::rc::autoreleasepool;
use objc2::runtime::Bool;
use objc2_foundation::{NSBundle, NSError, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotificationRequest,
    UNUserNotificationCenter,
};
use pulse_core::CoreResult;
use pulse_core::model::Notice;
use pulse_core::ports::Notifier;

use crate::{Rendered, SharedNoticeTexts, render};

/// Shows notices in the macOS Notification Center.
///
/// Created once at app start: inside an app bundle it asks the user for
/// permission then, without waiting, so the first notice is not lost to
/// the prompt. Outside a bundle every notice is dropped.
///
/// It keeps no copy of the user's answer: every notice is handed over and
/// macOS drops it while notifications are off for Pulse. So turning them
/// on in System Settings works at once, without a restart.
pub struct DesktopNotifier {
    texts: SharedNoticeTexts,
    bundled: bool,
}

impl DesktopNotifier {
    /// A notifier that words each notice with the words `texts` holds
    /// at that moment (the app changes them with the language).
    #[must_use]
    pub fn new(texts: SharedNoticeTexts) -> Self {
        let bundled = in_app_bundle();
        if bundled {
            ask_permission();
        }
        Self { texts, bundled }
    }
}

#[async_trait]
impl Notifier for DesktopNotifier {
    async fn notify(&self, notice: Notice) -> CoreResult<()> {
        if !self.bundled {
            return Ok(());
        }
        show(
            &identifier(&notice),
            &render(&notice, &self.texts.current()),
        );
        Ok(())
    }

    async fn withdraw_all(&self) -> CoreResult<()> {
        if self.bundled {
            withdraw_all();
        }
        Ok(())
    }
}

/// Whether this process runs from an app bundle with a bundle id.
fn in_app_bundle() -> bool {
    autoreleasepool(|_| {
        let bundle = NSBundle::mainBundle();
        bundle.bundlePath().to_string().ends_with(".app") && bundle.bundleIdentifier().is_some()
    })
}

/// Asks once for permission to show alerts. macOS remembers the answer
/// and applies it to every later notice; nothing here waits for it.
fn ask_permission() {
    autoreleasepool(|_| {
        let answered = RcBlock::new(|granted: Bool, _error: *mut NSError| {
            if !granted.as_bool() {
                tracing::debug!("notifications are off for Pulse");
            }
        });
        UNUserNotificationCenter::currentNotificationCenter()
            .requestAuthorizationWithOptions_completionHandler(
                UNAuthorizationOptions::Alert,
                &answered,
            );
    });
}

/// Hands a notice to the Notification Center and returns at once.
fn show(identifier: &str, rendered: &Rendered) {
    autoreleasepool(|_| {
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(&rendered.title));
        content.setBody(&NSString::from_str(&rendered.body));
        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
            &NSString::from_str(identifier),
            &content,
            None,
        );
        let added = RcBlock::new(|error: *mut NSError| {
            if !error.is_null() {
                tracing::debug!("the system did not take a notice");
            }
        });
        UNUserNotificationCenter::currentNotificationCenter()
            .addNotificationRequest_withCompletionHandler(&request, Some(&added));
    });
}

/// Removes Pulse's notices from the Notification Center and the ones
/// not yet shown; returns at once.
fn withdraw_all() {
    autoreleasepool(|_| {
        let center = UNUserNotificationCenter::currentNotificationCenter();
        center.removeAllDeliveredNotifications();
        center.removeAllPendingNotificationRequests();
    });
}

/// The notice's identifier: a newer notice with the same one replaces
/// the older, so a busy chat shows one notice, not a stack. Ids are
/// random UUIDs, not content.
fn identifier(notice: &Notice) -> String {
    match notice {
        Notice::NewMessage { conversation, .. } => conversation.to_string(),
        Notice::NewMessages { .. } => "pulse-new-mail".to_owned(),
        Notice::SendProblem { conversation, .. } => format!("send-{conversation}"),
    }
}

#[cfg(test)]
mod tests {
    use pulse_core::ConversationId;

    use super::*;
    use crate::NoticeTexts;

    #[tokio::test]
    async fn outside_an_app_bundle_notices_are_dropped() {
        // A test binary is no app bundle: the framework would abort the
        // process if it were called.
        let notifier = DesktopNotifier::new(SharedNoticeTexts::new(NoticeTexts::english()));
        let notice = Notice::NewMessage {
            conversation: ConversationId::new(),
            sender: Some("Anna".into()),
            text: Some("Hi".into()),
        };
        notifier.notify(notice).await.unwrap();
        notifier.withdraw_all().await.unwrap();
    }
}
