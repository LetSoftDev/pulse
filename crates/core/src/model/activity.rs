//! What an account's background work is doing, for the account list
//! (spec §2.3 `AccountStateChanged`). Kept in memory by the workers, never
//! stored.

/// The state of an account's sync worker.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AccountActivity {
    /// Not running (never started, or stopped).
    #[default]
    Stopped,
    /// Connecting and signing in.
    Connecting,
    /// Fetching mail.
    Syncing,
    /// Up to date, waiting for changes.
    Idle,
    /// The server cannot be reached; retrying with backoff.
    Offline,
    /// The provider refused the credentials: the user must sign in again
    /// (or enter the password). Retried on `sync_now`.
    NeedsSignIn,
    /// The server answered in a way retrying will not fix (an untrusted
    /// certificate, no STARTTLS, no INBOX): retried rarely, and on
    /// `sync_now`. Also a local storage failure, retried with backoff.
    Failed,
}
