//! macOS: the LocalAuthentication framework (ADR 0041). It asks for Touch ID or
//! the password of the Mac in a window of the system's own.

mod framework;

use async_trait::async_trait;
use pulse_core::model::OwnerAnswer;
use pulse_core::ports::OwnerCheck;
use pulse_core::{CoreError, CoreResult};
use tokio::sync::oneshot;

/// The owner of this Mac, or anyone they gave its password or added a
/// fingerprint of.
#[derive(Debug, Default)]
pub struct SystemOwnerCheck;

#[async_trait]
impl OwnerCheck for SystemOwnerCheck {
    async fn confirm(&self, reason: &str) -> CoreResult<OwnerAnswer> {
        // macOS raises an exception without one.
        if reason.trim().is_empty() {
            return Err(CoreError::Validation(
                "macOS has to say what it asks for".into(),
            ));
        }
        if let Err(code) = framework::may_ask() {
            return obstacle(code);
        }
        let (answer, answered) = oneshot::channel();
        framework::ask(reason, answer);
        // No answer at all is not a yes.
        Ok(match answered.await {
            Ok(true) => OwnerAnswer::Confirmed,
            Ok(false) | Err(_) => OwnerAnswer::Refused,
        })
    }
}

/// What it means that macOS cannot ask, by the code of its `LAError`.
fn obstacle(code: isize) -> CoreResult<OwnerAnswer> {
    match code {
        // `LAErrorPasscodeNotSet`. This one opens the lock, so no other may.
        -5 => Ok(OwnerAnswer::Unavailable),
        _ => Err(CoreError::Auth(format!(
            "macOS cannot ask for the owner of this Mac ({code})"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Nothing here may ask: the question would come up on the screen of whoever
    // runs the tests.

    #[test]
    fn only_a_mac_without_a_password_counts_as_one() {
        assert_eq!(obstacle(-5).unwrap(), OwnerAnswer::Unavailable);
        // Touch ID that is locked, missing or not set up, a broken context, a
        // Mac nobody sits at, and whatever comes later.
        for other in [-1, -2, -4, -6, -7, -8, -10, -1004, 0, 1] {
            assert!(matches!(obstacle(other), Err(CoreError::Auth(_))));
        }
    }

    #[tokio::test]
    async fn without_a_reason_nothing_is_asked() {
        let refused = SystemOwnerCheck.confirm(" ").await;
        assert!(matches!(refused, Err(CoreError::Validation(_))));
    }
}
