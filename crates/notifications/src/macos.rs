//! macOS: the UserNotifications framework (ADR 0010).
//!
//! The framework works only in an app bundle: outside one (`cargo run`,
//! tests) `currentNotificationCenter` raises an Objective-C exception that
//! aborts the process, so nothing here calls it unless the process is a
//! bundle.

mod buttons;
mod delegate;

use async_trait::async_trait;
use block2::RcBlock;
use objc2::rc::autoreleasepool;
use objc2::runtime::Bool;
use objc2_foundation::{NSArray, NSBundle, NSError, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotificationRequest,
    UNUserNotificationCenter,
};
use pulse_core::model::Notice;
use pulse_core::ports::Notifier;
use pulse_core::{ConversationId, CoreResult};

use crate::responses::{Buttons, identifier, identifiers_of};
use crate::{NoticeTexts, OnNoticeResponse, SharedNoticeTexts, render};

/// Shows notices in the macOS Notification Center.
///
/// Created once at app start: inside an app bundle it asks the user for
/// permission then, without waiting, so the first notice is not lost to
/// the prompt. Outside a bundle every notice is dropped.
///
/// It keeps no copy of the user's answer: every notice is handed over and
/// macOS drops it while notifications are off for Pulse. So turning them
/// on in System Settings works at once, without a restart.
///
/// A click on a notice brings Pulse to the front (macOS does that); a button
/// leaves it where it is. Both are reported.
pub struct DesktopNotifier {
    texts: SharedNoticeTexts,
    bundled: bool,
}

impl DesktopNotifier {
    /// A notifier that words each notice with the words `texts` holds
    /// at that moment (the app changes them with the language) and tells
    /// `on_response` what the user does with each.
    ///
    /// Create it once, before the app's event loop starts: only then is
    /// the response that started Pulse reported too.
    #[must_use]
    pub fn new(texts: SharedNoticeTexts, on_response: OnNoticeResponse) -> Self {
        let bundled = in_app_bundle();
        if bundled {
            autoreleasepool(|_| {
                delegate::report_responses(
                    &UNUserNotificationCenter::currentNotificationCenter(),
                    on_response,
                );
            });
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
        show(&notice, &self.texts.current());
        Ok(())
    }

    async fn withdraw(&self, conversations: &[ConversationId]) -> CoreResult<()> {
        if self.bundled {
            withdraw(conversations);
        }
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
fn show(notice: &Notice, texts: &NoticeTexts) {
    let rendered = render(notice, texts);
    autoreleasepool(|_| {
        let center = UNUserNotificationCenter::currentNotificationCenter();
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(&rendered.title));
        content.setBody(&NSString::from_str(&rendered.body));
        if let Some(buttons) = Buttons::of(notice) {
            // Each time: the language may be another one by now.
            buttons::register(&center, texts);
            content.setCategoryIdentifier(&NSString::from_str(buttons.category()));
        }
        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
            &NSString::from_str(&identifier(notice)),
            &content,
            None,
        );
        let added = RcBlock::new(|error: *mut NSError| {
            if !error.is_null() {
                tracing::debug!("the system did not take a notice");
            }
        });
        center.addNotificationRequest_withCompletionHandler(&request, Some(&added));
    });
}

/// Removes the notices about `conversations`; returns at once.
fn withdraw(conversations: &[ConversationId]) {
    autoreleasepool(|_| {
        let ids = conversations.iter().flat_map(|id| identifiers_of(*id));
        let ids: Vec<_> = ids.map(|id| NSString::from_str(&id)).collect();
        let ids = NSArray::from_retained_slice(&ids);
        let center = UNUserNotificationCenter::currentNotificationCenter();
        center.removeDeliveredNotificationsWithIdentifiers(&ids);
        center.removePendingNotificationRequestsWithIdentifiers(&ids);
    });
}

/// Removes Pulse's notices from the Notification Center and the ones
/// not yet shown; returns at once.
fn withdraw_all() {
    autoreleasepool(|_| {
        let center = UNUserNotificationCenter::currentNotificationCenter();
        // In this order: one that is shown in between is still taken back.
        center.removeAllPendingNotificationRequests();
        center.removeAllDeliveredNotifications();
    });
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::NoticeTexts;

    #[tokio::test]
    async fn outside_an_app_bundle_notices_are_dropped() {
        // A test binary is no app bundle: the framework would abort the
        // process if it were called.
        let texts = SharedNoticeTexts::new(NoticeTexts::english());
        let notifier = DesktopNotifier::new(texts, Arc::new(|_| {}));
        let notice = Notice::NewMessage {
            conversation: ConversationId::new(),
            group: false,
            sender: Some("Anna".into()),
            text: Some("Hi".into()),
        };
        notifier.notify(notice).await.unwrap();
        notifier.withdraw_all().await.unwrap();
    }
}
