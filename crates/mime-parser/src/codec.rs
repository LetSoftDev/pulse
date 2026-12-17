//! [`MimeCodec`] for the runtime to hand to the sync engine and the outbox.

use pulse_core::model::{IncomingMessage, OutgoingMessage};
use pulse_core::ports::MimeCodec;
use pulse_core::{CoreResult, Timestamp};

use crate::{attachment_content, build_message, parse_message};

/// The `mail-parser`/`mail-builder` codec. Stateless: share one instance.
#[derive(Clone, Copy, Debug, Default)]
pub struct MailCodec;

impl MimeCodec for MailCodec {
    fn parse(&self, raw: &[u8], fallback_date: Timestamp) -> CoreResult<IncomingMessage> {
        Ok(parse_message(raw, fallback_date)?)
    }

    fn attachment_content(&self, raw: &[u8], part_path: &str) -> CoreResult<Vec<u8>> {
        Ok(attachment_content(raw, part_path)?)
    }

    fn build(&self, message: &OutgoingMessage) -> CoreResult<Vec<u8>> {
        Ok(build_message(message)?)
    }
}
