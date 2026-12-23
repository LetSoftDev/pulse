//! Starting Pulse: the runtime, or the reason it cannot start.

use pulse_runtime::StartErrorKind;
use pulse_ui::screens::StartProblem;

/// The screen that explains a start error.
pub fn problem_of(kind: StartErrorKind) -> StartProblem {
    match kind {
        StartErrorKind::AlreadyRunning => StartProblem::AlreadyRunning,
        StartErrorKind::KeychainUnavailable => StartProblem::KeychainUnavailable,
        StartErrorKind::MasterKeyMissing => StartProblem::MasterKeyMissing,
        StartErrorKind::MasterKeyDamaged => StartProblem::MasterKeyDamaged,
        StartErrorKind::WrongKey => StartProblem::WrongKey,
        StartErrorKind::DatabaseLost => StartProblem::DatabaseLost,
        StartErrorKind::Other => StartProblem::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_start_error_kind_maps_to_its_screen() {
        let cases = [
            (StartErrorKind::AlreadyRunning, StartProblem::AlreadyRunning),
            (
                StartErrorKind::KeychainUnavailable,
                StartProblem::KeychainUnavailable,
            ),
            (
                StartErrorKind::MasterKeyMissing,
                StartProblem::MasterKeyMissing,
            ),
            (
                StartErrorKind::MasterKeyDamaged,
                StartProblem::MasterKeyDamaged,
            ),
            (StartErrorKind::WrongKey, StartProblem::WrongKey),
            (StartErrorKind::DatabaseLost, StartProblem::DatabaseLost),
            (StartErrorKind::Other, StartProblem::Other),
        ];
        for (kind, problem) in cases {
            assert_eq!(problem_of(kind), problem);
        }
    }
}
