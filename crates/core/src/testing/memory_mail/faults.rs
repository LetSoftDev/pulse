//! What a test can make the in-memory server do differently: offer
//! CONDSTORE, and go wrong with refused connections and sends, a server
//! that does not answer, refused or missing message data, and outages.

use super::server::{InMemoryMailServer, MemoryFolder};
use crate::CoreError;
use crate::model::SendOutcome;

impl InMemoryMailServer {
    /// The next `connect` (or `send`, which connects too) fails with
    /// `error`; queued errors are used in order.
    pub fn fail_next_connection(&self, error: CoreError) {
        self.state().connect_errors.push_back(error);
    }

    /// While `error` is set, the SMTP side fails with it at sign-in; IMAP
    /// works as before.
    pub fn set_smtp_error(&self, error: Option<CoreError>) {
        self.state().smtp_error = error;
    }

    /// The next `connect` panics, as a bug in an adapter would: for the
    /// tests of restarting a worker after a panic.
    pub fn panic_next_connection(&self) {
        self.state().panic_on_connect = true;
    }

    /// The next `send` panics before it delivers anything (the outbox job
    /// is `Sending` by then).
    pub fn panic_next_send(&self) {
        self.state().panic_on_send = true;
    }

    /// The next `send` returns `outcome` without delivering anything
    /// (unless it is `Accepted`); queued outcomes are used in order.
    pub fn push_send_outcome(&self, outcome: SendOutcome) {
        self.state().send_outcomes.push_back(outcome);
    }

    /// While `held`, every `send` waits before it connects, as when the
    /// server does not answer; releasing lets the waiting sends go on.
    pub fn hold_sends(&self, held: bool) {
        self.state().sends_held = held;
        self.shared.changed.notify_waiters();
    }

    /// While `held`, every `send` waits after the end of the message, as
    /// when the server is slow to accept it: too late to stop it.
    pub fn hold_answers(&self, held: bool) {
        self.state().answers_held = held;
        self.shared.changed.notify_waiters();
    }

    /// While `held`, every `connect` waits, as for a server that takes the
    /// connection and says nothing.
    pub fn hold_connections(&self, held: bool) {
        self.state().connects_held = held;
        self.shared.changed.notify_waiters();
    }

    /// Waits until a `connect` waits for
    /// [`hold_connections`](Self::hold_connections) to end.
    pub async fn connection_held(&self) {
        // Bounded: a caller that never connects fails its test, not hangs.
        for _ in 0..10_000 {
            if self.state().connect_waited {
                return;
            }
            tokio::task::yield_now().await;
        }
        panic!("nothing waited for a connection");
    }

    /// Starts or ends an outage of the whole server: while it lasts,
    /// `connect` and `send` fail with `Network`, and so does every call of
    /// a session opened before it (an idling one returns at once). Those
    /// sessions stay closed after the outage, as dropped connections do.
    pub fn set_offline(&self, offline: bool) {
        let mut state = self.state();
        if offline && !state.offline {
            state.outages += 1;
        }
        state.offline = offline;
        drop(state);
        self.shared.changed.notify_waiters();
    }

    /// From now on, every fetch of a range that holds `uid` fails with
    /// `Protocol` and ends the session, as when a message is nested
    /// deeper than `pulse-email`'s guard allows. A header-only fetch fails
    /// too: the nesting is in its `BODYSTRUCTURE`.
    pub fn refuse_fetch(&self, login: &str, folder: &str, uid: u32) {
        if let Some(folder) = self
            .state()
            .users
            .get_mut(login)
            .and_then(|user| user.folders.get_mut(folder))
        {
            folder.refused.push(uid);
        }
    }

    /// From now on, every fetch of a range that holds `uid` (whole or
    /// header only) fails with `Protocol`, as a `NO` without a code would;
    /// the session stays usable.
    pub fn deny_fetch(&self, login: &str, folder: &str, uid: u32) {
        self.with_folder_mut(login, folder, |folder| folder.denied.push(uid));
    }

    /// Ends a [`Self::deny_fetch`]: `uid` is served again.
    pub fn allow_fetch(&self, login: &str, folder: &str, uid: u32) {
        self.with_folder_mut(login, folder, |folder| folder.denied.retain(|d| *d != uid));
    }

    /// Starts or ends an outage: while it lasts, every fetch of messages
    /// or flags in `folder` fails with `Protocol`, as a server answering
    /// `NO` without a code to every `UID FETCH` would.
    pub fn set_fetch_outage(&self, login: &str, folder: &str, on: bool) {
        self.with_folder_mut(login, folder, |folder| folder.outage = on);
    }

    /// Starts or ends a refusal of message data: while it lasts, every
    /// fetch of messages in `folder` (whole or header only) fails with
    /// `Protocol`, as a throttled or over-quota server answering `NO` to
    /// `UID FETCH` would, while flags are still served.
    pub fn set_body_refusal(&self, login: &str, folder: &str, on: bool) {
        self.with_folder_mut(login, folder, |folder| folder.bodies_refused = on);
    }

    /// Lists `uid` in fetches but leaves its body out (`on`), or sends it
    /// again (`!on`).
    pub fn set_body_omitted(&self, login: &str, folder: &str, uid: u32, on: bool) {
        self.with_folder_mut(login, folder, |folder| {
            folder.omitted.retain(|omitted| *omitted != uid);
            if on {
                folder.omitted.push(uid);
            }
        });
    }

    /// From now on, fetching a single part of `uid` fails with `Protocol`
    /// and ends the session.
    pub fn refuse_fetch_part(&self, login: &str, folder: &str, uid: u32) {
        self.with_folder_mut(login, folder, |folder| folder.parts_refused.push(uid));
    }

    /// The next `logout` of any session never answers, as a server that
    /// stopped talking without closing the connection.
    pub fn hang_next_logout(&self) {
        self.state().hang_logout = true;
    }

    /// From now on, moving messages out of `folder` fails with `Protocol`
    /// (a `NO`), the session staying usable.
    pub fn refuse_move(&self, login: &str, folder: &str) {
        self.with_folder_mut(login, folder, |folder| folder.moves_refused = true);
    }

    /// From now on, `find_by_message_id` in `folder` fails with `Protocol`
    /// (a `NO`), the session staying usable.
    pub fn refuse_search(&self, login: &str, folder: &str) {
        self.with_folder_mut(login, folder, |folder| folder.searches_refused = true);
    }

    /// From now on, `folder` has mod-sequences, as on a server with
    /// CONDSTORE.
    pub fn use_condstore(&self, login: &str, folder: &str) {
        self.with_folder_mut(login, folder, |folder| folder.condstore = true);
    }

    /// From now on, changing flags in `folder` fails with `Protocol` (a
    /// read-only folder), the session staying usable.
    pub fn refuse_flags(&self, login: &str, folder: &str) {
        self.with_folder_mut(login, folder, |folder| folder.flags_refused = true);
    }

    fn with_folder_mut(&self, login: &str, folder: &str, change: impl FnOnce(&mut MemoryFolder)) {
        if let Some(folder) = self
            .state()
            .users
            .get_mut(login)
            .and_then(|user| user.folders.get_mut(folder))
        {
            change(folder);
        }
    }
}
