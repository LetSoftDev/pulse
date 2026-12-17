//! Full-text search (FR-05).

use std::fmt;

use async_trait::async_trait;

use crate::{ConversationId, CoreResult, MessageId, Timestamp};

/// One search result.
#[derive(Clone, PartialEq, Eq)]
pub struct SearchHit {
    /// The matching message.
    pub message_id: MessageId,
    /// Its conversation.
    pub conversation_id: ConversationId,
    /// Text around the match.
    pub snippet: String,
    /// Message date.
    pub date: Timestamp,
}

impl fmt::Debug for SearchHit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SearchHit")
            .field("message_id", &self.message_id)
            .field("conversation_id", &self.conversation_id)
            .finish_non_exhaustive()
    }
}

/// Searches stored messages. Indexing is the store's job (spec §2.1).
#[async_trait]
pub trait SearchIndex: Send + Sync {
    /// Messages matching every word of `query` (prefix match, case and
    /// diacritics ignored), newest first, at most `limit`. A query without
    /// words returns nothing.
    ///
    /// Queries are bounded: only the first 32 words count, each cut to 64
    /// characters (longer queries would exceed FTS5's expression limits).
    async fn search(&self, query: &str, limit: u32) -> CoreResult<Vec<SearchHit>>;
}
