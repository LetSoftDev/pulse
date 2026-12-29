//! Deleting all local data from the window (plan U34, I12): the runtime
//! and the log guard sit in one slot shared by quitting and a
//! wipe. The wipe borrows the runtime and puts it back (the window's
//! tasks keep running on it); quitting shuts it down.

use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;

use futures_util::FutureExt as _;
use pulse_runtime::{LogGuard, PulseRuntime, WipeError, WipeScope};
use pulse_ui::app::{Wipe, WipeOutcome};
use tokio::task::AbortHandle;

use crate::local_data::delete_logs;
use crate::login_item::LoginItem;
use crate::open_files::OpenFiles;
use crate::system_side::forget_mail;

/// What quitting and a wipe end.
#[derive(Default)]
pub struct Live {
    /// Pulse, until it quits; out of the slot while a wipe
    /// runs.
    pub runtime: Option<PulseRuntime>,
    /// The log, flushed when dropped.
    pub log_guard: Option<LogGuard>,
    /// The work of the notifications' buttons: a wipe ends it first, so
    /// that a late reply is not written over deleted data.
    pub buttons: Option<AbortHandle>,
    /// A wipe running or finished: closing waits for it.
    pub wiping: Option<JoinHandle<()>>,
    /// A wipe deleted the data: closing then saves no draft and deletes
    /// WebKit's folders.
    pub wiped: bool,
}

/// What a wipe deletes besides the data folder; `None` where there is
/// nothing.
#[derive(Clone)]
pub struct Extras {
    /// The files opened in other apps.
    pub open_files: Option<Arc<OpenFiles>>,
    /// Pulse no longer starts at login: a fresh start sets that up again.
    pub login_item: Option<LoginItem>,
    /// The folder of the logs.
    pub log_dir: Option<PathBuf>,
}

/// The slot, shared by quitting and the wipe.
pub type SharedLive = Arc<Mutex<Live>>;

/// The slot, also after a panic elsewhere (its fields stay whole).
pub fn lock(live: &Mutex<Live>) -> MutexGuard<'_, Live> {
    live.lock().unwrap_or_else(PoisonError::into_inner)
}

/// [`Platform::wipe`](pulse_ui::app::Platform::wipe): runs [`run`] on a
/// plain thread and hands its outcome to the UI's future.
pub fn wipe(live: SharedLive, extras: Extras, scope: WipeScope) -> Wipe {
    Arc::new(move || {
        let (sender, receiver) = tokio::sync::oneshot::channel();
        let (shared, extras) = (live.clone(), extras.clone());
        // A plain thread, never `spawn_blocking`: inside the runtime
        // `PulseRuntime::wipe` could not wait for the workers.
        let started = std::thread::Builder::new()
            .name("pulse-wipe".into())
            .spawn(move || {
                let outcome = run(&shared, &extras, scope);
                let _ = sender.send(outcome);
            });
        let started = started.map(|handle| lock(&live).wiping = Some(handle));
        async move {
            started?;
            receiver
                .await
                .map_err(|_| io::Error::other("the wipe stopped"))?
        }
        .boxed()
    })
}

/// Stops Pulse and deletes its keychain entries and data folder
/// (`PulseRuntime::wipe`), then the opened files and the launch agent,
/// then — once the log guard is dropped, so nothing is written after — the
/// log files.
/// WebKit's folders are deleted when the window is gone.
fn run(live: &Mutex<Live>, extras: &Extras, scope: WipeScope) -> io::Result<WipeOutcome> {
    let Some(mut runtime) = lock(live).runtime.take() else {
        return Err(io::Error::other("Pulse is not running"));
    };
    if let Some(buttons) = lock(live).buttons.take() {
        buttons.abort();
    }
    let wiped = runtime.wipe(scope);
    {
        let mut live = lock(live);
        live.runtime = Some(runtime);
        live.wiped = !matches!(wiped, Err(WipeError::InsideAsyncRuntime));
    }
    let outcome = outcome_of(wiped)?;
    forget_mail();
    if let Some(files) = &extras.open_files
        && let Err(error) = files.clean()
    {
        tracing::warn!(kind = ?error.kind(), "opened files could not be removed");
    }
    if let Some(item) = &extras.login_item
        && let Err(error) = item.set(false)
    {
        tracing::warn!(kind = ?error.kind(), "the launch agent could not be removed");
    }
    let log_guard = lock(live).log_guard.take();
    drop(log_guard);
    if let Some(dir) = &extras.log_dir {
        // The log is closed: a failure can only be ignored.
        let _ = delete_logs(dir);
    }
    Ok(outcome)
}

/// What the UI is told of `PulseRuntime::wipe`'s result.
fn outcome_of(wiped: Result<(), WipeError>) -> io::Result<WipeOutcome> {
    match wiped {
        Ok(()) => Ok(WipeOutcome::default()),
        Err(WipeError::Secrets(left)) => {
            tracing::warn!(left, "keychain entries left after deleting the data");
            Ok(WipeOutcome {
                keychain_left: left,
                files_left: false,
            })
        }
        Err(WipeError::Files { keychain_left, .. }) => {
            tracing::warn!(keychain_left, "Pulse's data files could not all be deleted");
            Ok(WipeOutcome {
                keychain_left,
                files_left: true,
            })
        }
        // Cannot happen on this thread; nothing was deleted, so nothing
        // else is.
        Err(WipeError::InsideAsyncRuntime) => {
            Err(io::Error::other("the wipe ran inside the runtime"))
        }
    }
}
