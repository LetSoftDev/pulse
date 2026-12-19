//! The Objective-C object macOS tells about clicks on Pulse's notices.
//!
//! **The only file in the workspace with `unsafe`** (ADR 0015,
//! ENGINEERING §5; `tests/unsafe_stays_here.rs` checks it): a delegate has
//! to be an Objective-C class, and `objc2` cannot check that a class keeps
//! the promises written next to each `unsafe` below. Keep the file to the
//! class itself; everything that can be safe Rust lives elsewhere.

use std::sync::OnceLock;

use block2::DynBlock;
use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{define_class, extern_methods};
use objc2_user_notifications::{
    UNNotificationResponse, UNUserNotificationCenter, UNUserNotificationCenterDelegate,
};

use crate::clicks::{OnNoticeClick, conversation_of};

/// Who is told about clicks. A static, because the process has one
/// notification center with one delegate, and an object without fields
/// needs no hand-written `unsafe` initializer.
static ON_CLICK: OnceLock<OnNoticeClick> = OnceLock::new();

define_class!(
    // SAFETY: `NSObject` has no subclassing requirements, and the class
    // does not implement `Drop`.
    #[unsafe(super(NSObject))]
    #[name = "PulseNoticeDelegate"]
    struct NoticeDelegate;

    // SAFETY: the class inherits from `NSObject`, which implements it.
    unsafe impl NSObjectProtocol for NoticeDelegate {}

    // SAFETY: the method has the signature the protocol declares, and the
    // object has no state, so any thread may call it.
    unsafe impl UNUserNotificationCenterDelegate for NoticeDelegate {
        // SAFETY: the selector and the types are those of the protocol.
        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn did_receive(
            &self,
            _center: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            done: &DynBlock<dyn Fn()>,
        ) {
            // Pulse's notices have no buttons, so a response is a click.
            let identifier = response.notification().request().identifier();
            clicked(&identifier.to_string());
            done.call(());
        }
    }
);

impl NoticeDelegate {
    extern_methods!(
        // SAFETY: `NSObject`'s `new`; the class adds no fields that would
        // need an initializer of their own.
        #[unsafe(method(new))]
        fn new() -> Retained<Self>;
    );
}

/// Tells the app that the notice with `identifier` was clicked, and which
/// conversation it is about, if one.
fn clicked(identifier: &str) {
    if let Some(on_click) = ON_CLICK.get() {
        on_click(conversation_of(identifier));
    }
}

/// Makes `center` report clicks to `on_click` for as long as the process
/// runs; only the first call counts. Must run before the app's event loop
/// starts, or macOS does not deliver the click that started the app.
pub(super) fn report_clicks(center: &UNUserNotificationCenter, on_click: OnNoticeClick) {
    if ON_CLICK.set(on_click).is_err() {
        return;
    }
    let delegate = NoticeDelegate::new();
    center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    // The center keeps only a weak reference: leaked on purpose, it must
    // live as long as the process.
    std::mem::forget(delegate);
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use objc2::sel;
    use pulse_core::ConversationId;

    use super::*;

    // The center itself aborts outside an app bundle, so a real click is
    // checked by hand (`apps/client/README.md`).
    #[test]
    fn the_class_registers_and_answers_clicks() {
        let delegate = NoticeDelegate::new();
        assert!(delegate.respondsToSelector(sel!(
            userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:
        )));
    }

    #[test]
    fn every_click_is_reported_with_its_conversation_if_it_has_one() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = seen.clone();
        let on_click: OnNoticeClick = Arc::new(move |id| sink.lock().unwrap().push(id));
        assert!(ON_CLICK.set(on_click).is_ok());
        let conversation = ConversationId::new();
        clicked(&conversation.to_string());
        clicked("pulse-new-mail");
        assert_eq!(*seen.lock().unwrap(), [Some(conversation), None]);
    }
}
