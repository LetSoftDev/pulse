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

/// Whether an account's outgoing (SMTP) server takes mail. Kept apart from
/// [`AccountActivity`]: one server may work while the other refuses, and
/// mail that waits must not look as if it was on its way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SendingState {
    /// Nothing is known to stop it.
    #[default]
    Ready,
    /// The server cannot be reached; the queue is tried again with backoff.
    Offline,
    /// The server refused the credentials: the user must sign in again.
    /// Tried again rarely, and on `sync_now`.
    NeedsSignIn,
    /// The credentials could not be read or stored; tried again with
    /// backoff.
    Failed,
}
