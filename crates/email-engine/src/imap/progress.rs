//! Inactivity timeouts. A command fails when no byte has moved for a whole
//! timeout, not when it takes long: a large fetch or append over a slow
//! link keeps going as long as data flows. The same wrapper runs every
//! byte received through the nesting guard (`depth.rs`).

use std::future::Future;
use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::task::{Context, Poll};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

use super::depth::DepthGuard;
use super::reply::TaggedReply;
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

/// A connection that reports its traffic to a [`Progress`] and refuses a
/// response nested deeper than the parser can take ([`DepthGuard`]). After
/// a refusal every read fails: the response stream is broken.
#[derive(Debug)]
pub(crate) struct Watched<S> {
    inner: S,
    progress: Progress,
    guard: DepthGuard,
    refused: bool,
}

impl<S> Watched<S> {
    /// Wraps `inner`; the returned `Progress` sees its traffic.
    pub(crate) fn new(inner: S) -> (Self, Progress) {
        let progress = Progress::default();
        let watched = Self {
            inner,
            progress: progress.clone(),
            guard: DepthGuard::default(),
            refused: false,
        };
        (watched, progress)
    }

    /// The last tagged completion received since the previous call
    /// (`reply.rs`).
    pub(crate) fn take_reply(&mut self) -> Option<TaggedReply> {
        self.guard.take_reply()
    }

    /// The connection, for a TLS upgrade after `STARTTLS`.
    pub(crate) fn into_inner(self) -> S {
        self.inner
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for Watched<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        if self.refused {
            return Poll::Ready(Err(io::ErrorKind::InvalidData.into()));
        }
        let before = buf.filled().len();
        let poll = Pin::new(&mut self.inner).poll_read(cx, buf);
        if matches!(poll, Poll::Ready(Ok(()))) && buf.filled().len() > before {
            self.progress.bump();
            let this = &mut *self;
            if let Err(error) = this.guard.scan(&buf.filled()[before..]) {
                // The parser must never see these bytes.
                buf.set_filled(before);
                this.refused = true;
                return Poll::Ready(Err(error));
            }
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
