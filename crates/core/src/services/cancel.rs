//! Giving up a wait the user no longer wants.

use std::future::poll_fn;
use std::pin::pin;
use std::task::Poll;

/// `work`'s result, or `None` if `cancelled` finished first; `work` is
/// then dropped. (`tokio::select!` needs a feature core does not enable.)
pub(super) async fn unless<T>(
    cancelled: impl Future<Output = ()>,
    work: impl Future<Output = T>,
) -> Option<T> {
    let (mut cancelled, mut work) = (pin!(cancelled), pin!(work));
    poll_fn(|cx| match work.as_mut().poll(cx) {
        Poll::Ready(done) => Poll::Ready(Some(done)),
        Poll::Pending => cancelled.as_mut().poll(cx).map(|()| None),
    })
    .await
}
