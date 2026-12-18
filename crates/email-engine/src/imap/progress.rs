//! Inactivity timeouts. A command fails when no byte has moved for a whole
//! timeout, not when it takes long: a large fetch or append over a slow
//! link keeps going as long as data flows.

use std::future::Future;
use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::task::{Context, Poll};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

use crate::EmailError;

/// Counts reads and writes that moved at least one byte.
#[derive(Clone, Debug, Default)]
pub(crate) struct Progress(Arc<AtomicU64>);

impl Progress {
    fn bump(&self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }

    fn count(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
}

/// A connection that reports its traffic to a [`Progress`].
#[derive(Debug)]
pub(crate) struct Watched<S> {
    inner: S,
    progress: Progress,
}

impl<S> Watched<S> {
    /// Wraps `inner`; the returned `Progress` sees its traffic.
    pub(crate) fn new(inner: S) -> (Self, Progress) {
        let progress = Progress::default();
        let watched = Self {
            inner,
            progress: progress.clone(),
        };
        (watched, progress)
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for Watched<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buf.filled().len();
        let poll = Pin::new(&mut self.inner).poll_read(cx, buf);
        if matches!(poll, Poll::Ready(Ok(()))) && buf.filled().len() > before {
            self.progress.bump();
        }
        poll
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Watched<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let poll = Pin::new(&mut self.inner).poll_write(cx, buf);
        if matches!(poll, Poll::Ready(Ok(written)) if written > 0) {
            self.progress.bump();
        }
        poll
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

/// Runs `future` until it ends, or until a whole `limit` passes with no
/// traffic on `progress`'s connection. The check runs once per `limit`,
/// so a stall is noticed after one to two times `limit`.
pub(crate) async fn until_idle<F: Future>(
    future: F,
    progress: &Progress,
    limit: Duration,
) -> Result<F::Output, EmailError> {
    tokio::pin!(future);
    loop {
        let seen = progress.count();
        match tokio::time::timeout(limit, future.as_mut()).await {
            Ok(output) => return Ok(output),
            Err(_) if progress.count() == seen => return Err(EmailError::Timeout),
            Err(_) => {}
        }
    }
}
