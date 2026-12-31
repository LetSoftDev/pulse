//! Platforms without a desktop build yet (Linux, Windows): nobody to ask.

use async_trait::async_trait;
use pulse_core::CoreResult;
use pulse_core::model::OwnerAnswer;
use pulse_core::ports::OwnerCheck;

/// Cannot ask, so the lock cannot be turned on: this platform has no desktop
/// build in this iteration.
#[derive(Debug, Default)]
pub struct SystemOwnerCheck;

#[async_trait]
impl OwnerCheck for SystemOwnerCheck {
    async fn confirm(&self, _reason: &str) -> CoreResult<OwnerAnswer> {
        Ok(OwnerAnswer::Unavailable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn nobody_can_be_asked() {
        let answer = SystemOwnerCheck.confirm("open").await.unwrap();
        assert_eq!(answer, OwnerAnswer::Unavailable);
    }
}
