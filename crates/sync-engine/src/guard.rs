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

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::Duration;

    use super::*;

    fn backoff() -> Backoff {
        Backoff::new(Duration::from_secs(1), Duration::from_secs(1), 0)
    }

    type Worker = std::pin::Pin<Box<dyn Future<Output = ()> + Send>>;

    /// A worker that panics when it runs, counting how often it was made.
    fn panicking(made: &Arc<AtomicU32>) -> impl FnMut() -> Worker {
        let made = Arc::clone(made);
        move || {
            made.fetch_add(1, Ordering::SeqCst);
            Box::pin(async { panic!("the worker failed") })
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_worker_cancelled_when_it_panicked_is_not_restarted() {
        let cancel = CancellationToken::new();
        let made = Arc::new(AtomicU32::new(0));
        let token = cancel.clone();
        let on_panic = move || token.cancel();
        let guarded = restarting("test", backoff(), cancel, on_panic, panicking(&made));
        tokio::time::timeout(Duration::from_secs(60), guarded)
            .await
            .expect("it gives up");
        assert_eq!(made.load(Ordering::SeqCst), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_worker_cancelled_while_waiting_to_restart_is_not_restarted() {
        let cancel = CancellationToken::new();
        let made = Arc::new(AtomicU32::new(0));
        let token = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(100)).await;
            token.cancel();
        });
        let guarded = restarting("test", backoff(), cancel, || {}, panicking(&made));
        tokio::time::timeout(Duration::from_secs(60), guarded)
            .await
            .expect("it gives up");
        assert_eq!(made.load(Ordering::SeqCst), 1);
    }
}
