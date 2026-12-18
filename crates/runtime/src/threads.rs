//! The tokio runtime Pulse's background work runs on.

use std::io;

use tokio::runtime::Runtime;

/// Stack size of the worker threads. IMAP responses are parsed
/// recursively; `pulse-email` limits the nesting, and a large stack is
/// the second line of defence against a hostile server.
pub(crate) const WORKER_STACK_BYTES: usize = 8 * 1024 * 1024;

/// At most this many threads for blocking work (SQLite, MIME parsing,
/// the keychain, blob files). Tokio's default (512) would let a burst of
/// work start hundreds of threads; this is enough to keep reads apart
/// from a long write while bounding memory.
pub(crate) const MAX_BLOCKING_THREADS: usize = 16;

/// The runtime for the workers and the facade's blocking work.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "PulseRuntime::start uses it (next commit)")
)]
pub(crate) fn tokio_runtime() -> io::Result<Runtime> {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("pulse-worker")
        .thread_stack_size(WORKER_STACK_BYTES)
        .max_blocking_threads(MAX_BLOCKING_THREADS)
        .build()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use super::*;

    #[test]
    fn workers_are_named_and_blocking_threads_bounded() {
        let runtime = tokio_runtime().unwrap();
        let name = runtime
            .block_on(runtime.spawn(async { std::thread::current().name().map(str::to_owned) }))
            .unwrap();
        assert_eq!(name.as_deref(), Some("pulse-worker"));

        let running = Arc::new(AtomicUsize::new(0));
        let most = Arc::new(AtomicUsize::new(0));
        runtime.block_on(async {
            let tasks: Vec<_> = (0..=MAX_BLOCKING_THREADS)
                .map(|_| {
                    let (running, most) = (running.clone(), most.clone());
                    tokio::task::spawn_blocking(move || {
                        let now = running.fetch_add(1, Ordering::SeqCst) + 1;
                        most.fetch_max(now, Ordering::SeqCst);
                        std::thread::sleep(Duration::from_millis(100));
                        running.fetch_sub(1, Ordering::SeqCst);
                    })
                })
                .collect();
            let all = async {
                for task in tasks {
                    task.await.unwrap();
                }
            };
            tokio::time::timeout(Duration::from_secs(10), all)
                .await
                .expect("the blocking tasks finished");
        });
        assert_eq!(most.load(Ordering::SeqCst), MAX_BLOCKING_THREADS);
    }
}
