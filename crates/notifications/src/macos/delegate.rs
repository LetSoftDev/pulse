//! The Objective-C object macOS tells what the user did with
//! Pulse's notices.
//!
//! **One of the three files in the workspace with `unsafe`** (ADR 0015,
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
    UNNotificationResponse, UNTextInputNotificationResponse, UNUserNotificationCenter,
    UNUserNotificationCenterDelegate,
};

use crate::responses::{OnNoticeResponse, response};

/// Who is told about responses. A static, because the process has one
/// notification center with one delegate, and an object without fields
/// needs no hand-written `unsafe` initializer.
static ON_RESPONSE: OnceLock<OnNoticeResponse> = OnceLock::new();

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
            given: &UNNotificationResponse,
            done: &DynBlock<dyn Fn()>,
        ) {
            let identifier = given.notification().request().identifier();
            let action = given.actionIdentifier();
            let typed = given.downcast_ref::<UNTextInputNotificationResponse>();
            let text = typed.map(|typed| typed.userText().to_string());
            responded(&identifier.to_string(), &action.to_string(), text);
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

/// Tells the app what was done with the notice with `identifier`.
fn responded(identifier: &str, action: &str, text: Option<String>) {
    if let Some(on_response) = ON_RESPONSE.get()
        && let Some(response) = response(identifier, action, text)
    {
        on_response(response);
    }
}

/// Makes `center` report responses to `on_response` for as long as the process
/// runs; only the first call counts. Must run before the app's event loop
/// starts, or macOS does not deliver the response that started the app.
pub(super) fn report_responses(center: &UNUserNotificationCenter, on_response: OnNoticeResponse) {
    if ON_RESPONSE.set(on_response).is_err() {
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
    use crate::responses::{MARK_READ, NoticeAction, NoticeResponse};

    // The center itself aborts outside an app bundle, so a real click is
    // checked by hand (`apps/client/README.md`).
    #[test]
    fn the_class_registers_and_answers() {
        let delegate = NoticeDelegate::new();
        assert!(delegate.respondsToSelector(sel!(
            userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:
        )));
    }

    #[test]
    fn every_response_is_reported_with_its_conversation_if_it_has_one() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = seen.clone();
        let on_response: OnNoticeResponse = Arc::new(move |what| sink.lock().unwrap().push(what));
        assert!(ON_RESPONSE.set(on_response).is_ok());
        let conversation = ConversationId::new();
        responded(&conversation.to_string(), "a click", None);
        responded("pulse-new-mail", "a click", None);
        responded(&conversation.to_string(), MARK_READ, None);
        assert_eq!(
            *seen.lock().unwrap(),
            [
                NoticeResponse::Open(Some(conversation)),
                NoticeResponse::Open(None),
                NoticeResponse::Act(conversation, NoticeAction::MarkRead),
            ]
        );
    }
}
