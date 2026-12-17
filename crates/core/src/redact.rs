//! A wrapper that keeps sensitive values out of logs.

use std::fmt;

/// Wraps a value that must never reach logs or error messages: addresses,
/// subjects, bodies, tokens, keys (`docs/ENGINEERING.md` §2).
///
/// Both `Debug` and `Display` print `[redacted]`; use [`Redacted::expose`] when
/// the value is really needed.
#[derive(Clone, Default, PartialEq, Eq, Hash)]
pub struct Redacted<T>(pub T);

impl<T> Redacted<T> {
    /// The wrapped value. Do not pass it to logging.
    #[must_use]
    pub const fn expose(&self) -> &T {
        &self.0
    }

    /// Unwraps the value.
    #[must_use]
    pub fn into_inner(self) -> T {
        self.0
    }
}

impl<T> fmt::Debug for Redacted<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}

impl<T> fmt::Display for Redacted<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formatting_never_shows_the_value() {
        let secret = Redacted("anna@pulse.example");
        assert_eq!(format!("{secret:?}"), "[redacted]");
        assert_eq!(format!("{secret}"), "[redacted]");
        assert_eq!(*secret.expose(), "anna@pulse.example");
    }
}
