//! Asking whether the user is the owner of the computer (ADR 0041).

use async_trait::async_trait;

use crate::CoreResult;
use crate::model::OwnerAnswer;

/// Has the system ask for a fingerprint or the password of the computer; Pulse
/// sees neither. Implemented by `pulse-device-owner` and by
/// `testing::FakeOwnerCheck` in tests.
#[async_trait]
pub trait OwnerCheck: Send + Sync {
    /// Asks, and takes until the user answers. `reason` is what for, in their
    /// language: macOS puts it after "Pulse is trying to".
    ///
    /// [`OwnerAnswer::Unavailable`] opens the lock, so it is only for a
    /// computer without a password; anything else that goes wrong is an error.
    async fn confirm(&self, reason: &str) -> CoreResult<OwnerAnswer>;
}
