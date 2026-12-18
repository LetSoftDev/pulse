//! Restarting a worker that panicked (M2.4 plan, decision 12).

use std::future::Future;
use std::panic::AssertUnwindSafe;

use futures_util::FutureExt;
use tokio_util::sync::CancellationToken;

use crate::backoff::Backoff;

/// Runs the worker `make` builds until it returns, starting a new one
/// after a panic, after `backoff`'s next delay.
///
/// The panic hook (`pulse-runtime`) has logged where the panic happened;
/// this logs only that a restart follows, never the payload, which may
/// hold mail content. A fresh worker is safe: workers rebuild their state
/// from the store, and the outbox worker first turns jobs left `Sending`
/// into `Uncertain` (ADR 0004), so a panic mid-send never sends twice.
///
/// Aborting the task that runs this aborts the worker too: it is polled
/// here, not spawned.
pub(crate) async fn restarting<F, Fut>(
    what: &'static str,
    mut backoff: Backoff,
    cancel: CancellationToken,
    on_panic: impl Fn(),
    mut make: F,
) where
    F: FnMut() -> Fut,
    Fut: Future<Output = ()>,
{
    loop {
        let ended = AssertUnwindSafe(make()).catch_unwind().await;
        if ended.is_ok() || cancel.is_cancelled() {
            return;
        }
        on_panic();
        let delay = backoff.next_delay();
        tracing::error!(worker = what, ?delay, "worker panicked; restarting");
        tokio::select! {
            () = cancel.cancelled() => return,
            () = tokio::time::sleep(delay) => {}
        }
    }
}
