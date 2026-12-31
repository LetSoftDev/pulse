//! A started Pulse: the tokio runtime, the workers and the facade.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use pulse_core::events::EventBus;
use pulse_core::facade::Pulse;
use pulse_core::model::AutoLock;
use pulse_core::ports::{
    BlobStore, Clock, MailSessions, MimeCodec, Notifier, SecretStore, Store, WorkerControl,
};
use pulse_core::services::{
    AddressBookService, AppLockService, CredentialService, KeyService, MailReader, MailWriter,
    collect_orphan_blobs,
};
use pulse_core::{CorePorts, CoreResult, PulseCore};
use pulse_mime::MailCodec;
use pulse_openpgp::PgpEngine;
use pulse_search::FtsSearch;
use pulse_storage::PassphraseArchiveCodec;
use pulse_sync::{Supervisor, SyncContext, SyncSettings};
use tokio::runtime::{Handle, Runtime};
use tokio::task::JoinHandle;

use crate::storage::open_storage;
use crate::threads::tokio_runtime;
use crate::wipe::delete_secrets;
use crate::{Adapters, StartError, SystemClock, WipeError, WipeScope};

/// How long `shutdown` lets blocking work (a database write, a keychain
/// call) finish after the workers stopped.
const BLOCKING_GRACE: Duration = Duration::from_secs(5);

/// A started Pulse: the tokio runtime, the workers and the facade.
///
/// The data directory stays locked while any facade handle lives, also
/// after [`shutdown`](Self::shutdown): a UI that keeps a
/// [`pulse`](Self::pulse) clone keeps another Pulse out of its data.
pub struct PulseRuntime {
    /// `None` once stopped; then `running` is too.
    runtime: Option<Runtime>,
    /// `None` once stopped or wiped.
    running: Option<Running>,
    /// The facade, kept until `self` is dropped: after a wipe its calls
    /// fail, but handing it out never does.
    pulse: Arc<dyn Pulse>,
    /// Where the data lives, for [`wipe`](Self::wipe).
    data_dir: PathBuf,
}

/// What `compose` started, kept until Pulse stops.
struct Running {
    supervisor: Arc<Supervisor>,
    /// The store and the keychain, for the wipe's keychain step.
    store: Arc<dyn Store>,
    secrets: Arc<dyn SecretStore>,
    /// For the wipe: the notices shown are withdrawn.
    notifier: Arc<dyn Notifier>,
    /// Closed when Pulse quits.
    app_lock: Arc<AppLockService>,
    /// The background task finishing interrupted account removals; the
    /// wipe aborts it so it cannot touch the keychain afterwards.
    resuming: JoinHandle<()>,
}

impl PulseRuntime {
    /// Starts Pulse on `data_dir`: opens the data (see `StartError` for
    /// what can go wrong), starts the outbox and every stored account's
    /// sync. An account that cannot be started is logged by id and
    /// skipped; `sync_now` or a restart tries again.
    ///
    /// Blocks. Call it from the app's main thread, never from an async
    /// task (tokio forbids blocking there).
    pub fn start(data_dir: &Path, adapters: Adapters) -> Result<Self, StartError> {
        let runtime = tokio_runtime()?;
        let (running, pulse) = runtime.block_on(compose(data_dir, adapters))?;
        tracing::info!("Pulse started");
        Ok(Self {
            runtime: Some(runtime),
            running: Some(running),
            pulse,
            data_dir: data_dir.to_owned(),
        })
    }

    /// The facade. Its futures run on any tokio runtime, this one's
    /// included ([`handle`](Self::handle)). After a [`wipe`](Self::wipe)
    /// its calls fail.
    #[must_use]
    pub fn pulse(&self) -> Arc<dyn Pulse> {
        Arc::clone(&self.pulse)
    }

    /// The runtime's handle, for a UI without a tokio runtime of its own.
    /// It works until [`shutdown`](Self::shutdown), also after a
    /// [`wipe`](Self::wipe).
    ///
    /// # Panics
    ///
    /// Never: the runtime lives until `shutdown`, which takes `self`.
    #[must_use]
    pub fn handle(&self) -> Handle {
        self.runtime
            .as_ref()
            .expect("set until shutdown, which takes self")
            .handle()
            .clone()
    }

    /// Sends what waits only to be taken back, stops the workers (each
    /// within its grace period, so a send in
    /// progress gets its result), then the runtime; after a wipe only the
    /// runtime. The data directory is released once no facade handle is
    /// left.
    ///
    /// Blocks. Call it from the app's main thread, never from an async
    /// task.
    pub fn shutdown(mut self) {
        self.stop();
    }

    /// Stops Pulse's work and deletes its local data (spec §6, U34), in
    /// an order that leaves nothing running that could write again:
    ///
    /// 1. the workers stop (no sync, send, OAuth refresh or on-demand
    ///    session runs any more), an interrupted account removal still
    ///    finishing in the background is aborted, and the notices shown or
    ///    pending are withdrawn (they quote mail);
    /// 2. the keychain store is closed to writes, so a keychain call
    ///    still running (it cannot be aborted) or a sign-in finishing
    ///    late cannot store a secret after the next step;
    /// 3. every account's keychain entry (accounts being removed too) and,
    ///    with [`WipeScope::WithMasterKey`], the master key are deleted; a
    ///    failure does not stop the rest;
    /// 4. Pulse's own files in the data directory are deleted
    ///    (`pulse_storage::delete_data_dir`), also while a facade handle
    ///    still holds the database open.
    ///
    /// The tokio runtime keeps running: the window's tasks run on it
    /// ([`handle`](Self::handle)) and it stays open to say what was left.
    /// [`shutdown`](Self::shutdown) stops it when Pulse quits.
    /// Facade calls fail afterwards: the app should quit. A second wipe
    /// only deletes the files again.
    ///
    /// [`WipeError::Secrets`] counts the keychain entries left behind
    /// (the files are deleted anyway); [`WipeError::Files`] says the files
    /// were not all deleted, and counts the keychain entries left too.
    ///
    /// Blocks. Call it on a plain `std::thread`, never inside a tokio
    /// runtime (an async task, or `spawn_blocking`, whose threads are
    /// inside one too): there it could not wait for the workers. That is
    /// refused with [`WipeError::InsideAsyncRuntime`], changing nothing.
    ///
    /// # Panics
    ///
    /// Never: the runtime lives until `shutdown`, which takes `self`.
    pub fn wipe(&mut self, scope: WipeScope) -> Result<(), WipeError> {
        if Handle::try_current().is_ok() {
            return Err(WipeError::InsideAsyncRuntime);
        }
        let failures = match self.running.take() {
            Some(running) => {
                let runtime = self
                    .runtime
                    .as_ref()
                    .expect("set until shutdown, which takes self");
                runtime.block_on(stop_and_sign_out(running, scope))
            }
            None => 0,
        };
        pulse_storage::delete_data_dir(&self.data_dir).map_err(|error| WipeError::Files {
            error,
            keychain_left: failures,
        })?;
        if failures > 0 {
            tracing::warn!(failures, "Pulse's data deleted, some keychain entries left");
            return Err(WipeError::Secrets(failures));
        }
        tracing::info!("Pulse's data deleted");
        Ok(())
    }

    fn stop(&mut self) {
        let Some(runtime) = self.runtime.take() else {
            return;
        };
        let running = self.running.take();
        // Inside a runtime (a drop in an async task, a test's panic) tokio
        // forbids blocking: the tasks are dropped without the grace.
        if Handle::try_current().is_ok() {
            drop(running);
            runtime.shutdown_background();
            return;
        }
        if let Some(running) = running {
            runtime.block_on(async {
                // The next start is locked, too: no notice may tell more.
                forget_notices(running.app_lock.lock().await);
                running.supervisor.send_held().await;
                running.supervisor.shutdown().await;
            });
        }
        runtime.shutdown_timeout(BLOCKING_GRACE);
        tracing::info!("Pulse stopped");
    }
}

impl Drop for PulseRuntime {
    /// A runtime not shut down (an early return, a panic) still stops its
    /// workers, so the data directory is not left locked.
    fn drop(&mut self) {
        self.stop();
    }
}

/// The wipe's steps 1 to 3 ([`PulseRuntime::wipe`]); returns how many
/// keychain entries are left.
async fn stop_and_sign_out(running: Running, scope: WipeScope) -> u32 {
    running.resuming.abort();
    running.supervisor.shutdown().await;
    if let Err(error) = running.notifier.withdraw_all().await {
        tracing::warn!(?error, "the notices shown could not be withdrawn");
    }
    running.secrets.close();
    delete_secrets(running.store.as_ref(), running.secrets.as_ref(), scope).await
}

/// Opens the data and wires the adapters into the workers and the facade.
async fn compose(
    data_dir: &Path,
    adapters: Adapters,
) -> Result<(Running, Arc<dyn Pulse>), StartError> {
    let Adapters {
        secrets,
        transport,
        finder,
        unsubscriber,
        authenticator,
        notifier,
        address_book,
        owner_check,
    } = adapters;
    let data = open_storage(data_dir, secrets.as_ref()).await?;
    let search = Arc::new(FtsSearch::new(data.store.database().clone()));
    let store: Arc<dyn Store> = Arc::new(data.store);
    let blobs: Arc<dyn BlobStore> = Arc::new(data.blobs);
    let codec: Arc<dyn MimeCodec> = Arc::new(MailCodec);
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let events = EventBus::default();
    // Before any worker or the facade exists: no `put` can be in flight,
    // so every file without a row is an orphan.
    match collect_orphan_blobs(store.as_ref(), blobs.as_ref()).await {
        Ok(collected) => tracing::debug!(collected, "orphan blob files deleted"),
        Err(error) => tracing::warn!(?error, "orphan blob files not collected"),
    }
    // One service for the workers and the facade: one refresh lock per
    // account.
    let credentials = Arc::new(CredentialService::new(
        secrets.clone(),
        authenticator,
        clock.clone(),
    ));
    let MailServices {
        keys,
        reader,
        writer,
    } = mail_services(&store, &blobs, &secrets, &codec, &clock);
    // The facade reads it, the notices of both name people from it.
    let address_book = AddressBookService::new(address_book, store.clone(), events.clone());
    let address_book = Arc::new(address_book);
    // Closed from the start, before there is a notice or a window.
    let app_lock = Arc::new(AppLockService::new(
        owner_check,
        store.clone(),
        notifier.clone(),
        clock.clone(),
        events.clone(),
        chosen_lock(store.auto_lock().await),
    ));
    if app_lock.current().locked {
        // Left by a run that did not end by itself.
        forget_notices(notifier.withdraw_all().await);
    }
    let supervisor = Supervisor::start(Arc::new(SyncContext {
        store: store.clone(),
        blobs: blobs.clone(),
        transport: transport.clone(),
        reader: reader.clone(),
        writer: writer.clone(),
        credentials: credentials.clone(),
        clock: clock.clone(),
        events: events.clone(),
        notifier: notifier.clone(),
        address_book: address_book.clone(),
        app_lock: app_lock.clone(),
        settings: SyncSettings::default(),
    }));
    start_accounts(&supervisor, store.as_ref()).await?;
    let workers: Arc<dyn WorkerControl> = supervisor.clone();
    let sessions: Arc<dyn MailSessions> = supervisor.clone();
    let core = Arc::new(PulseCore::new(CorePorts {
        store: store.clone(),
        blobs,
        search,
        transport,
        finder,
        unsubscriber,
        codec,
        archive: Arc::new(PassphraseArchiveCodec::default()),
        credentials,
        keys,
        reader,
        writer,
        workers,
        sessions,
        clock,
        events,
        notifier: notifier.clone(),
        address_book,
        app_lock: app_lock.clone(),
    }));
    let running = Running {
        supervisor,
        resuming: resume_account_deletions(core.clone()),
        store,
        secrets,
        notifier,
        app_lock,
    };
    Ok((running, core))
}

/// A choice that cannot be read, such as one a newer Pulse knows, must not turn
/// the lock off, nor keep the user out: Pulse starts locked, and they can choose
/// again.
fn chosen_lock(stored: CoreResult<AutoLock>) -> AutoLock {
    stored.unwrap_or_else(|error| {
        tracing::warn!(?error, "when Pulse locks could not be read");
        AutoLock::FiveMinutes
    })
}

/// The lock does not depend on whether the notices could be taken back.
fn forget_notices(outcome: CoreResult<()>) {
    if let Err(error) = outcome {
        tracing::warn!(?error, "notices of a locked Pulse may be left");
    }
}

/// The keys of encrypted mail, and what reads and writes mail with them. The
/// workers and the facade share them.
struct MailServices {
    keys: Arc<KeyService>,
    reader: Arc<MailReader>,
    writer: Arc<MailWriter>,
}

fn mail_services(
    store: &Arc<dyn Store>,
    blobs: &Arc<dyn BlobStore>,
    secrets: &Arc<dyn SecretStore>,
    codec: &Arc<dyn MimeCodec>,
    clock: &Arc<dyn Clock>,
) -> MailServices {
    let openpgp = Arc::new(PgpEngine);
    let keys = Arc::new(KeyService::new(
        store.clone(),
        secrets.clone(),
        openpgp.clone(),
        clock.clone(),
    ));
    let reader = Arc::new(MailReader::new(
        store.clone(),
        codec.clone(),
        openpgp.clone(),
        keys.clone(),
        clock.clone(),
    ));
    let writer = MailWriter::new(
        store.clone(),
        blobs.clone(),
        codec.clone(),
        openpgp,
        keys.clone(),
        reader.clone(),
        clock.clone(),
    );
    MailServices {
        keys,
        reader,
        writer: Arc::new(writer),
    }
}

/// Starts every stored account's sync; one that cannot start is logged
/// by id and skipped.
async fn start_accounts(supervisor: &Supervisor, store: &dyn Store) -> Result<(), StartError> {
    for account in store.accounts().await.map_err(StartError::Core)? {
        if let Err(error) = supervisor.start_account(account.id).await {
            tracing::warn!(account = ?account.id, ?error, "account not started");
        }
    }
    Ok(())
}

/// A removal that Pulse quit or crashed in: its account is hidden and
/// never started; finish it in the background.
fn resume_account_deletions(core: Arc<PulseCore>) -> JoinHandle<()> {
    tokio::spawn(async move {
        if let Err(error) = core.resume_account_deletions().await {
            tracing::warn!(?error, "an interrupted account removal did not finish");
        }
    })
}

#[cfg(test)]
#[path = "runtime_tests.rs"]
mod tests;
