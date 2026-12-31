//! What the workers share: the ports, and the settings that tune them.

use std::sync::Arc;
use std::time::Duration;

use pulse_core::events::EventBus;
use pulse_core::ports::{BlobStore, Clock, MAX_IDLE_WAIT, MailTransport, Notifier, Store};
use pulse_core::services::{
    AddressBookService, AppLockService, CredentialService, MailReader, MailWriter,
};

/// The ports the workers use, built once by the runtime.
pub struct SyncContext {
    /// Every store port.
    pub store: Arc<dyn Store>,
    /// Outbox MIME.
    pub blobs: Arc<dyn BlobStore>,
    /// IMAP sessions and SMTP sends.
    pub transport: Arc<dyn MailTransport>,
    /// Reads fetched mail, encrypted or not (off the async threads).
    pub reader: Arc<MailReader>,
    /// Knows whether an encrypted message can still go out.
    pub writer: Arc<MailWriter>,
    /// Credentials for each connection, refreshed when needed.
    pub credentials: Arc<CredentialService>,
    /// "Now", for cursors, schedules and the outbox.
    pub clock: Arc<dyn Clock>,
    /// Where changes are announced.
    pub events: EventBus,
    /// Desktop notices for arriving mail and failed sends. A notice that
    /// cannot be shown is logged and dropped: it never holds up the work.
    pub notifier: Arc<dyn Notifier>,
    /// The names of the user's address book, for the notices.
    pub address_book: Arc<AddressBookService>,
    /// Whether Pulse is locked, for the notices.
    pub app_lock: Arc<AppLockService>,
    /// Batch sizes, limits and delays.
    pub settings: SyncSettings,
}

/// Batch sizes, limits and delays. `Default` is what the app uses; tests
/// shrink them.
///
/// Memory: a batch holds at most `batch_bytes` (16 MiB) of raw mail plus
/// header-only messages' text parts (`text_part_limit` each); parsing
/// keeps a raw message and its parsed form at once, so one account
/// worker peaks at about three times `batch_bytes`, under 64 MiB.
#[derive(Clone, Debug)]
pub struct SyncSettings {
    /// UIDs fetched and stored per batch (one transaction each).
    pub batch_size: u32,
    /// Messages larger than this come as a header and a part list
    /// (`FetchedContent::HeaderOnly`).
    pub full_fetch_limit: u32,
    /// Whole bodies fetched per batch, by their `RFC822.SIZE`; a batch
    /// that would pass it ends early and the rest comes in the next one.
    pub batch_bytes: u64,
    /// The largest text part fetched for a header-only message's bubble.
    pub text_part_limit: u32,
    /// How long one IDLE waits before it is renewed.
    pub idle_wait: Duration,
    /// Without CONDSTORE: how many of the newest UIDs get their flags
    /// re-read, and how often.
    pub flag_window: u32,
    /// See `flag_window`.
    pub flag_refresh: Duration,
    /// First delay after a network failure; doubles up to `retry_max`.
    pub retry_first: Duration,
    /// The longest delay between retries, also used after errors that
    /// need the user (sign-in, certificates).
    pub retry_max: Duration,
    /// Outbox jobs handled per pass.
    pub outbox_batch: u32,
    /// How long `stop_account` and `shutdown` wait for a worker to end
    /// cleanly (log out) before aborting it.
    pub stop_grace: Duration,
    /// How long an on-demand connection stays open without work
    /// (ADR 0011).
    pub on_demand_linger: Duration,
    /// The longest one on-demand task may run, from when it starts; the
    /// transport's own connect and inactivity limits apply too.
    pub on_demand_timeout: Duration,
    /// How often due reminders are looked for: they come at most this late,
    /// after a start or a sleep at most twice this.
    pub reminder_check: Duration,
}

impl Default for SyncSettings {
    fn default() -> Self {
        Self {
            batch_size: 50,
            full_fetch_limit: 2 * 1024 * 1024,
            batch_bytes: 16 * 1024 * 1024,
            text_part_limit: 256 * 1024,
            idle_wait: MAX_IDLE_WAIT,
            flag_window: 1_000,
            flag_refresh: Duration::from_secs(10 * 60),
            retry_first: Duration::from_secs(5),
            retry_max: Duration::from_secs(15 * 60),
            outbox_batch: 20,
            stop_grace: Duration::from_secs(10),
            on_demand_linger: Duration::from_secs(2 * 60),
            on_demand_timeout: Duration::from_secs(15 * 60),
            reminder_check: Duration::from_secs(30),
        }
    }
}

/// How long until `at`, by `clock`; zero if it has passed.
pub(crate) fn until(clock: &dyn Clock, at: pulse_core::Timestamp) -> Duration {
    let millis = at.as_millis().saturating_sub(clock.now().as_millis());
    Duration::from_millis(u64::try_from(millis).unwrap_or(0))
}
