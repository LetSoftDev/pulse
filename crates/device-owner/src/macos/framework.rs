//! The part of Apple's LocalAuthentication framework that Pulse uses.
//!
//! **One of the three files in the workspace with `unsafe`** (ADR 0041,
//! ENGINEERING §5; `crates/notifications/tests/unsafe_stays_here.rs` checks
//! it): the framework is Objective-C, and the compiler cannot check that the
//! class and methods below are declared as Apple declares them. Keep the file to
//! these declarations and the few calls of them.

use std::sync::{Mutex, PoisonError};

use block2::{DynBlock, RcBlock};
use objc2::rc::Retained;
use objc2::runtime::{Bool, NSObject};
use objc2::{extern_class, extern_methods};
use objc2_foundation::{NSError, NSString};
use tokio::sync::oneshot;

/// `LAPolicyDeviceOwnerAuthentication`: Touch ID or Apple Watch where there is
/// one, or the password of the Mac.
const DEVICE_OWNER: isize = 2;

extern_class!(
    // SAFETY: a direct subclass of `NSObject`.
    #[unsafe(super(NSObject))]
    #[name = "LAContext"]
    struct Context;
);

impl Context {
    extern_methods!(
        // SAFETY: `NSObject`'s `new`; Apple's samples make one this way.
        #[unsafe(method(new))]
        fn new() -> Retained<Self>;

        // SAFETY: the declared types; `false` means there is an error.
        #[unsafe(method(canEvaluatePolicy:error:_))]
        fn can_evaluate(&self, policy: isize) -> Result<(), Retained<NSError>>;

        // SAFETY: the declared types. macOS calls the block on a queue of its
        // own, so what it holds must be `Send`: see `ask`, the only caller. An
        // empty reason raises an exception, which the caller of `ask` rules out.
        #[unsafe(method(evaluatePolicy:localizedReason:reply:))]
        fn evaluate(&self, policy: isize, reason: &NSString, reply: &Reply);
    );
}

/// What macOS calls with the answer: yes or no, and why not.
type Reply = DynBlock<dyn Fn(Bool, *mut NSError)>;

/// Whether macOS can ask; if not, the code of the `LAError` that says why.
/// Nothing comes up on the screen.
pub(super) fn may_ask() -> Result<(), isize> {
    let possible = Context::new().can_evaluate(DEVICE_OWNER);
    possible.map_err(|error| error.code())
}

/// Has macOS ask the user in a window of its own, and tells `answer` whether
/// they are the owner. `reason` must not be empty.
///
/// A new context each time: one that was answered could say yes again without
/// asking.
pub(super) fn ask(reason: &str, answer: oneshot::Sender<bool>) {
    let context = Context::new();
    let answer = Mutex::new(Some(answer));
    let kept = context.clone();
    // Called on another thread. The sender is `Send`, and a context may be used
    // and released on any thread.
    let reply = RcBlock::new(move |confirmed: Bool, _: *mut NSError| {
        // The question needs its context until now.
        let _ = &kept;
        let answer = answer.lock().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(answer) = answer {
            // Nobody waits any more: Pulse is quitting.
            let _ = answer.send(confirmed.as_bool());
        }
    });
    context.evaluate(DEVICE_OWNER, &NSString::from_str(reason), &reply);
}

#[cfg(test)]
mod tests {
    use objc2::{ClassType as _, sel};

    use super::*;

    /// Without calling it: the question would come up on the screen of whoever
    /// runs the tests.
    #[test]
    fn the_question_is_declared_as_apple_declares_it() {
        Context::class()
            .verify_sel::<(isize, &NSString, &Reply), ()>(
                sel!(evaluatePolicy:localizedReason:reply:),
            )
            .unwrap();
    }

    /// The answer depends on the Mac; a wrong declaration panics here.
    #[test]
    fn looking_whether_it_can_be_asked_shows_nothing() {
        let _ = may_ask();
    }
}
