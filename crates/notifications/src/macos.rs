//! macOS: the UserNotifications framework (ADR 0010).
//!
//! The framework works only in an app bundle: outside one (`cargo run`,
//! tests) `currentNotificationCenter` raises an Objective-C exception that
//! aborts the process, so nothing here calls it unless the process is a
//! bundle.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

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

use crate::{NoticeTexts, Rendered, render};

/// The user has not answered the permission prompt yet.
const UNKNOWN: u8 = 0;
const GRANTED: u8 = 1;
const DENIED: u8 = 2;

/// Shows notices in the macOS Notification Center.
///
/// Created once at app start: inside an app bundle it asks the user for
/// permission then, without waiting, so the first notice is not lost to
/// the prompt. Outside a bundle every notice is dropped.
pub struct DesktopNotifier {
    texts: NoticeTexts,
    bundled: bool,
    /// [`UNKNOWN`], [`GRANTED`] or [`DENIED`], set by the framework's
    /// answer to the permission request.
    permission: Arc<AtomicU8>,
}

impl DesktopNotifier {
    /// A notifier that words notices with `texts`.
    #[must_use]
    pub fn new(texts: NoticeTexts) -> Self {
        let bundled = in_app_bundle();
        let permission = Arc::new(AtomicU8::new(UNKNOWN));
        if bundled {
            ask_permission(Arc::clone(&permission));
        }
        Self {
            texts,
            bundled,
            permission,
        }
    }
}

#[async_trait]
impl Notifier for DesktopNotifier {
    async fn notify(&self, notice: Notice) -> CoreResult<()> {
        // While the answer is unknown the notice is still handed over:
        // the system shows it if the user allows notifications meanwhile
        // and drops it otherwise.
        if !self.bundled || self.permission.load(Ordering::Relaxed) == DENIED {
            return Ok(());
        }
        show(&identifier(&notice), &render(&notice, &self.texts));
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

/// Asks once for permission to show alerts; the answer arrives later on
/// a framework thread.
fn ask_permission(permission: Arc<AtomicU8>) {
    autoreleasepool(|_| {
        let answered = RcBlock::new(move |granted: Bool, _error: *mut NSError| {
            let state = if granted.as_bool() { GRANTED } else { DENIED };
            permission.store(state, Ordering::Relaxed);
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

    #[tokio::test]
    async fn outside_an_app_bundle_notices_are_dropped() {
        // A test binary is no app bundle: the framework would abort the
        // process if it were called.
        let notifier = DesktopNotifier::new(NoticeTexts::english());
        let notice = Notice::NewMessage {
            conversation: ConversationId::new(),
            sender: Some("Anna".into()),
            text: Some("Hi".into()),
        };
        notifier.notify(notice).await.unwrap();
    }
}
