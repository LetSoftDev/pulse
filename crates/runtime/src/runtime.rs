//! A started Pulse: the tokio runtime, the workers and the facade.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use pulse_core::events::EventBus;
use pulse_core::facade::Pulse;
use pulse_core::ports::{BlobStore, Clock, MailSessions, MimeCodec, Store, WorkerControl};
use pulse_core::services::{CredentialService, collect_orphan_blobs};
use pulse_core::{CorePorts, PulseCore};
use pulse_mime::MailCodec;
use pulse_search::FtsSearch;
use pulse_storage::PassphraseArchiveCodec;
use pulse_sync::{Supervisor, SyncContext, SyncSettings};
use tokio::runtime::{Handle, Runtime};

use crate::storage::open_storage;
use crate::threads::tokio_runtime;
use crate::{Adapters, StartError, SystemClock};

/// How long `shutdown` lets blocking work (a database write, a keychain
/// call) finish after the workers stopped.
const BLOCKING_GRACE: Duration = Duration::from_secs(5);

/// A started Pulse: the tokio runtime, the workers and the facade.
///
/// The data directory stays locked while any facade handle lives, also
/// after [`shutdown`](Self::shutdown): a UI that keeps a
/// [`pulse`](Self::pulse) clone keeps another Pulse out of its data.
pub struct PulseRuntime {
    /// `None` once stopped; then the other fields are too.
    runtime: Option<Runtime>,
    supervisor: Option<Arc<Supervisor>>,
    pulse: Option<Arc<dyn Pulse>>,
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
        let (supervisor, pulse) = runtime.block_on(compose(data_dir, adapters))?;
        tracing::info!("Pulse started");
        Ok(Self {
            runtime: Some(runtime),
            supervisor: Some(supervisor),
            pulse: Some(pulse),
        })
    }

    /// The facade. Its futures run on any tokio runtime, this one's
    /// included ([`handle`](Self::handle)).
    ///
    /// # Panics
    ///
    /// Never: the facade lives until `shutdown`, which takes `self`.
    #[must_use]
    pub fn pulse(&self) -> Arc<dyn Pulse> {
        Arc::clone(
            self.pulse
                .as_ref()
                .expect("set until shutdown, which takes self"),
        )
    }

    /// The runtime's handle, for a UI without a tokio runtime of its own.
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

    /// Stops the workers (each within its grace period, so a send in
    /// progress gets its result), then the runtime. The data directory is
    /// released once no facade handle is left.
    ///
    /// Blocks. Call it from the app's main thread, never from an async
    /// task.
    pub fn shutdown(mut self) {
        self.stop();
    }

    fn stop(&mut self) {
        let Some(runtime) = self.runtime.take() else {
            return;
        };
        let supervisor = self.supervisor.take();
        self.pulse = None;
        // Inside a runtime (a drop in an async task, a test's panic) tokio
        // forbids blocking: the tasks are dropped without the grace.
        if Handle::try_current().is_ok() {
            runtime.shutdown_background();
            return;
        }
        if let Some(supervisor) = supervisor {
            runtime.block_on(supervisor.shutdown());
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

/// Opens the data and wires the adapters into the workers and the facade.
async fn compose(
    data_dir: &Path,
    adapters: Adapters,
) -> Result<(Arc<Supervisor>, Arc<dyn Pulse>), StartError> {
    let Adapters {
        secrets,
        transport,
        authenticator,
        notifier,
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
        secrets,
        authenticator,
        clock.clone(),
    ));
    let supervisor = Supervisor::start(Arc::new(SyncContext {
        store: store.clone(),
        blobs: blobs.clone(),
        transport: transport.clone(),
        codec: codec.clone(),
        credentials: credentials.clone(),
        clock: clock.clone(),
        events: events.clone(),
        notifier,
        settings: SyncSettings::default(),
    }));
    for account in store.accounts().await.map_err(StartError::Core)? {
        if let Err(error) = supervisor.start_account(account.id).await {
            tracing::warn!(account = ?account.id, ?error, "account not started");
        }
    }
    let workers: Arc<dyn WorkerControl> = supervisor.clone();
    let sessions: Arc<dyn MailSessions> = supervisor.clone();
    let core = Arc::new(PulseCore::new(CorePorts {
        store,
        blobs,
        search,
        transport,
        codec,
        archive: Arc::new(PassphraseArchiveCodec::default()),
        credentials,
        workers,
        sessions,
        clock,
        events,
    }));
    // A removal that Pulse quit or crashed in: its account is hidden and
    // never started; finish it in the background.
    let resuming = core.clone();
    tokio::spawn(async move {
        if let Err(error) = resuming.resume_account_deletions().await {
            tracing::warn!(?error, "an interrupted account removal did not finish");
        }
    });
    let pulse: Arc<dyn Pulse> = core;
    Ok((supervisor, pulse))
}

#[cfg(test)]
#[path = "runtime_tests.rs"]
mod tests;
