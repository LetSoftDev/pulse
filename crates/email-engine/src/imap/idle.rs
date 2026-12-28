//! IMAP IDLE (RFC 2177) for [`ImapSession`]: wait for a change, a wake-up
//! or the end of the wait, then end IDLE cleanly so the session stays
//! usable.

use std::iter;
use std::time::Duration;

use async_imap::extensions::idle::IdleResponse;
use async_imap::imap_proto::{Response, Status};
use async_imap::types::UnsolicitedResponse;
use pulse_core::model::{IdleBaseline, IdleOutcome};
use pulse_core::ports::MAX_IDLE_WAIT;
use tokio::sync::Notify;

use super::Stream;
use super::progress::until_idle;
use super::selected::canonical;
use super::session::{ImapSession, imap};
use crate::EmailError;

impl<S: Stream + 'static> ImapSession<S> {
    /// `MailSession::idle`: selects `folder`, reports changes the server
    /// already pushed, then idles (or, without IDLE, just waits).
    pub(super) async fn idle_in(
        &mut self,
        folder: &str,
        synced: IdleBaseline,
        max_wait: Duration,
        wake: &Notify,
    ) -> Result<IdleOutcome, EmailError> {
        let max_wait = max_wait.min(MAX_IDLE_WAIT);
        let was_selected = self
            .selected
            .as_ref()
            .is_some_and(|selected| selected.folder == canonical(folder));
        let selected = self.select(folder, false).await?;
        // A fresh SELECT already counts mail that arrived after the
        // caller's STATUS; IDLE would only report later changes.
        if selected.uidvalidity != synced.uidvalidity || selected.uid_next > synced.uid_next {
            self.drain_changes();
            return Ok(IdleOutcome::Changed);
        }
        // Changes the server reported while the folder stayed selected
        // since the caller's last sync would not be reported again.
        // Responses left from another folder are dropped either way.
        let changed = self.drain_changes();
        if was_selected && changed {
            return Ok(IdleOutcome::Changed);
        }
        if !self.features.idle {
            return Ok(tokio::select! {
                () = tokio::time::sleep(max_wait) => IdleOutcome::TimedOut,
                () = wake.notified() => IdleOutcome::Woken,
            });
        }
        self.idle_wait(max_wait, wake).await
    }

    /// Whether the server reported a change to the selected folder since
    /// the last command (`EXISTS`, `EXPUNGE`, `RECENT` or a `FETCH`).
    fn drain_changes(&mut self) -> bool {
        self.session.as_ref().is_some_and(|session| {
            any_change(iter::from_fn(|| {
                session.unsolicited_responses.try_recv().ok()
            }))
        })
    }

    /// `IDLE` … `DONE`. Starting and ending IDLE run under the inactivity
    /// timeout; the wait itself is bounded by `max_wait`.
    async fn idle_wait(
        &mut self,
        max_wait: Duration,
        wake: &Notify,
    ) -> Result<IdleOutcome, EmailError> {
        let session = self.session.take().ok_or(EmailError::SessionClosed)?;
        let selected = self.selected.take();
        let progress = self.progress.clone();
        let pushed = session.unsolicited_responses.clone();
        let mut handle = session.idle();
        until_idle(handle.init(), &progress, self.timeout)
            .await?
            .map_err(imap)?;
        let deadline = tokio::time::Instant::now() + max_wait;
        // Changes announced between our `IDLE` and the server's `+` went to
        // `pushed`, not to the wait below, and are not announced again.
        let already_changed = any_change(iter::from_fn(|| pushed.try_recv().ok()));
        let outcome = loop {
            if already_changed {
                break IdleOutcome::Changed;
            }
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            // Dropping the stop source interrupts the wait: keep it alive.
            let (wait, _stop) = handle.wait_with_timeout(remaining);
            let response = tokio::select! {
                response = wait => response.map_err(imap)?,
                () = wake.notified() => break IdleOutcome::Woken,
            };
            match response {
                // `* OK Still here`: a keep-alive, not a change.
                IdleResponse::NewData(data)
                    if matches!(
                        data.parsed(),
                        Response::Data {
                            status: Status::Ok,
                            ..
                        }
                    ) => {}
                IdleResponse::NewData(_) => break IdleOutcome::Changed,
                IdleResponse::Timeout => break IdleOutcome::TimedOut,
                IdleResponse::ManualInterrupt => break IdleOutcome::Woken,
            }
        };
        let session = until_idle(handle.done(), &progress, self.timeout)
            .await?
            .map_err(imap)?;
        self.session = Some(session);
        self.selected = selected;
        Ok(outcome)
    }
}

/// Whether any of `responses` reports a change to the folder. Takes them
/// all, so none is left to be taken for a later change.
fn any_change(responses: impl Iterator<Item = UnsolicitedResponse>) -> bool {
    responses.fold(false, |changed, response| {
        changed
            | match response {
                UnsolicitedResponse::Exists(_)
                | UnsolicitedResponse::Expunge(_)
                | UnsolicitedResponse::Recent(_) => true,
                UnsolicitedResponse::Other(data) => matches!(data.parsed(), Response::Fetch(..)),
                _ => false,
            }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::imap::session::tests::{BARE, FULL, SELECT_INBOX, scripted};
    use pulse_core::ports::MailSession;

    /// Matches `SELECT_INBOX`: nothing new since the caller's sync.
    const SYNCED: IdleBaseline = IdleBaseline {
        uidvalidity: 7,
        uid_next: 12,
    };

    #[tokio::test]
    async fn idle_times_out_wakes_and_reports_changes() {
        let (mut session, server) = scripted(
            FULL,
            vec![
                SELECT_INBOX,
                ("IDLE", "{tag} OK idle done\r\n"),
                ("IDLE", "{tag} OK idle done\r\n"),
            ],
            None,
        )
        .await;
        let wake = Notify::new();
        let outcome = session
            .idle("INBOX", SYNCED, Duration::from_millis(200), &wake)
            .await
            .unwrap();
        assert_eq!(outcome, IdleOutcome::TimedOut);
        wake.notify_one(); // a stored wake-up: the next idle returns at once
        let outcome = session
            .idle("INBOX", SYNCED, Duration::from_secs(10), &wake)
            .await
            .unwrap();
        assert_eq!(outcome, IdleOutcome::Woken);
        let seen = server.await.unwrap();
        assert_eq!(
            seen.iter().filter(|line| *line == "DONE").count(),
            2,
            "{seen:?}"
        );

        let (mut session, server) = scripted(
            FULL,
            vec![SELECT_INBOX, ("IDLE", "{tag} OK idle done\r\n")],
            Some("* 4 EXISTS\r\n"),
        )
        .await;
        let outcome = session
            .idle("INBOX", SYNCED, Duration::from_secs(10), &Notify::new())
            .await
            .unwrap();
        assert_eq!(outcome, IdleOutcome::Changed);
        server.await.unwrap();
    }

    /// The server may announce mail between our `IDLE` and its `+ idling`.
    /// It is not announced again, so waiting on would miss it.
    #[tokio::test]
    async fn mail_announced_while_idle_starts_is_reported() {
        let (mut session, server) = scripted(
            FULL,
            vec![SELECT_INBOX, ("IDLE", "{tag} OK idle done\r\n")],
            Some("{now}* 4 EXISTS\r\n"),
        )
        .await;
        let outcome = session
            .idle("INBOX", SYNCED, Duration::from_secs(2), &Notify::new())
            .await
            .unwrap();
        assert_eq!(outcome, IdleOutcome::Changed);
        let seen = server.await.unwrap();
        assert_eq!(seen.last().map(String::as_str), Some("DONE"), "{seen:?}");
    }

    /// Mail that arrived after the caller's STATUS shows in SELECT's
    /// UIDNEXT: reported without starting IDLE.
    #[tokio::test]
    async fn mail_newer_than_the_callers_sync_is_reported_at_once() {
        let (mut session, server) = scripted(FULL, vec![SELECT_INBOX], None).await;
        let behind = IdleBaseline {
            uid_next: 10,
            ..SYNCED
        };
        let outcome = session
            .idle("INBOX", behind, Duration::from_secs(10), &Notify::new())
            .await
            .unwrap();
        assert_eq!(outcome, IdleOutcome::Changed);
        let seen = server.await.unwrap();
        assert!(!seen.iter().any(|line| line.contains("IDLE")), "{seen:?}");
    }

    /// Sync fetches and then idles in the same folder: it stays selected,
    /// and mail the server announced during the fetch is reported at once
    /// (`SyncPlan` puts the watched folder last for this).
    #[tokio::test]
    async fn mail_announced_while_fetching_is_reported_without_selecting_again() {
        let (mut session, server) = scripted(
            FULL,
            vec![
                SELECT_INBOX,
                (
                    "UID FETCH 11:11 (UID FLAGS)",
                    "* 3 FETCH (UID 11 FLAGS ())\r\n* 4 EXISTS\r\n{tag} OK done\r\n",
                ),
            ],
            None,
        )
        .await;
        session.fetch_flags("INBOX", 11..=11, None).await.unwrap();
        let outcome = session
            .idle("INBOX", SYNCED, Duration::from_secs(10), &Notify::new())
            .await
            .unwrap();
        assert_eq!(outcome, IdleOutcome::Changed);
        let seen = server.await.unwrap();
        let selects = seen
            .iter()
            .filter(|line| line.starts_with("SELECT"))
            .count();
        assert_eq!(selects, 1, "{seen:?}");
        assert!(!seen.iter().any(|line| line.contains("IDLE")), "{seen:?}");
    }

    #[tokio::test]
    async fn without_idle_the_session_just_waits() {
        let (mut session, server) = scripted(
            BARE,
            vec![(
                "SELECT \"INBOX\"",
                "* OK [UIDVALIDITY 7] ok\r\n{tag} OK done\r\n",
            )],
            None,
        )
        .await;
        let outcome = session
            .idle("INBOX", SYNCED, Duration::from_millis(50), &Notify::new())
            .await
            .unwrap();
        assert_eq!(outcome, IdleOutcome::TimedOut);
        server.await.unwrap();
    }
}
