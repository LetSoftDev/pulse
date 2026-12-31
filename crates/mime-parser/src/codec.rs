//! [`MimeCodec`] for the runtime to hand to the sync engine and the outbox.

use async_trait::async_trait;
use pulse_core::model::{
    CleanHtml, DecryptedContent, EmbeddedImages, IncomingMessage, Invitation, OutgoingMessage,
    PartialMessage, PhotoPreview, RemoteImages, UnsubscribeHeaders,
};
use pulse_core::ports::MimeCodec;
use pulse_core::{CoreError, CoreResult, Timestamp};

use tokio::sync::Semaphore;

use crate::{
    MimeError, attachment_content, build_content, build_encrypted, build_message, clean_html,
    decode_transfer, embedded_images, encrypted_content, parse_content, parse_message,
    parse_partial_message, photo_preview, read_invitation, unsubscribe_headers,
};

/// One photo is drawn at a time: each may take [`MAX_PHOTO_PIXEL_BYTES`].
///
/// [`MAX_PHOTO_PIXEL_BYTES`]: crate::MAX_PHOTO_PIXEL_BYTES
static DRAWING: Semaphore = Semaphore::const_new(1);

/// The `mail-parser`/`mail-builder` codec. Stateless: share one instance.
/// Every method runs on tokio's blocking pool, so it needs a tokio
/// runtime.
#[derive(Clone, Copy, Debug, Default)]
pub struct MailCodec;

#[async_trait]
impl MimeCodec for MailCodec {
    async fn parse(&self, raw: Vec<u8>, fallback_date: Timestamp) -> CoreResult<IncomingMessage> {
        off_the_runtime(move || parse_message(&raw, fallback_date)).await
    }

    async fn parse_partial(&self, partial: PartialMessage) -> CoreResult<IncomingMessage> {
        off_the_runtime(move || parse_partial_message(&partial)).await
    }

    async fn encrypted_content(&self, raw: Vec<u8>) -> CoreResult<Option<Vec<u8>>> {
        off_the_runtime(move || encrypted_content(&raw)).await
    }

    async fn parse_content(&self, content: Vec<u8>) -> CoreResult<DecryptedContent> {
        off_the_runtime(move || parse_content(&content)).await
    }

    async fn attachment_content(&self, raw: Vec<u8>, part_path: String) -> CoreResult<Vec<u8>> {
        off_the_runtime(move || attachment_content(&raw, &part_path)).await
    }

    async fn decode_part(&self, body: Vec<u8>, transfer_encoding: String) -> CoreResult<Vec<u8>> {
        off_the_runtime(move || Ok(decode_transfer(&body, &transfer_encoding))).await
    }

    async fn build(&self, message: OutgoingMessage) -> CoreResult<Vec<u8>> {
        off_the_runtime(move || build_message(&message)).await
    }

    async fn build_content(&self, message: OutgoingMessage) -> CoreResult<Vec<u8>> {
        off_the_runtime(move || build_content(&message)).await
    }

    async fn build_encrypted(
        &self,
        envelope: OutgoingMessage,
        encrypted: Vec<u8>,
    ) -> CoreResult<Vec<u8>> {
        off_the_runtime(move || build_encrypted(&envelope, encrypted)).await
    }

    async fn clean_html(
        &self,
        html: String,
        remote: RemoteImages,
        embedded: EmbeddedImages,
    ) -> CoreResult<CleanHtml> {
        off_the_runtime(move || clean_html(&html, remote, embedded)).await
    }

    async fn embedded_images(&self, raw: Vec<u8>) -> CoreResult<EmbeddedImages> {
        off_the_runtime(move || embedded_images(&raw)).await
    }

    async fn unsubscribe_headers(&self, raw: Vec<u8>) -> CoreResult<Option<UnsubscribeHeaders>> {
        off_the_runtime(move || unsubscribe_headers(&raw)).await
    }

    async fn photo_preview(&self, content: Vec<u8>) -> CoreResult<Option<PhotoPreview>> {
        // Held by the work itself: it goes on when nobody waits any more.
        let turn = DRAWING.acquire().await;
        off_the_runtime(move || {
            let _turn = turn;
            Ok(photo_preview(&content))
        })
        .await
    }

    async fn read_invitation(&self, content: Vec<u8>) -> CoreResult<Option<Invitation>> {
        off_the_runtime(move || Ok(read_invitation(&content))).await
    }
}

/// Runs `work` on tokio's blocking pool. A panic in it becomes `Protocol`
/// (the same input would panic again, so the caller must not retry); a
/// task cancelled because the runtime is shutting down becomes `Network`,
/// which callers retry later.
async fn off_the_runtime<T, F>(work: F) -> CoreResult<T>
where
    F: FnOnce() -> Result<T, MimeError> + Send + 'static,
    T: Send + 'static,
{
    match tokio::task::spawn_blocking(work).await {
        Ok(result) => Ok(result?),
        Err(error) if error.is_panic() => {
            Err(CoreError::Protocol("the message could not be read".into()))
        }
        Err(_) => Err(CoreError::Network("Pulse is shutting down".into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The work runs off the runtime: on a current-thread runtime it
    /// waits for a value only another task of that runtime sends. Run
    /// inline, it would block the one thread, the value would never come,
    /// and the wait would give up.
    #[tokio::test(flavor = "current_thread")]
    async fn work_does_not_block_the_runtime() {
        let (send, receive) = std::sync::mpsc::channel();
        tokio::spawn(async move { send.send(7).unwrap() });
        let got = off_the_runtime(move || {
            receive
                .recv_timeout(std::time::Duration::from_secs(10))
                .map_err(|_| MimeError::NoSender)
        })
        .await
        .unwrap();
        assert_eq!(got, 7);
    }

    #[tokio::test]
    async fn a_panic_is_a_permanent_protocol_error() {
        let result: CoreResult<()> = off_the_runtime(|| panic!("hostile input")).await;
        assert!(matches!(result, Err(CoreError::Protocol(_))), "{result:?}");
    }
}
