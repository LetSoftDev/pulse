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
    /// Plain text taken from the message, untrusted: render it as text,
    /// never as HTML. Highlighting, when added, will come as match ranges,
    /// not markup.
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
    /// Messages matching every word of `query` (prefix match, case ignored,
    /// Latin diacritics ignored, and the letters of
    /// [`SEARCH_FOLDS`](crate::rules::SEARCH_FOLDS) folded, so `отчет`
    /// finds `Отчёт`), newest first, at most `limit`. A query without words
    /// returns nothing.
    ///
    /// Queries are bounded: only the first words count and each is cut short
    /// (see `pulse_search::MAX_TERMS` and `pulse_search::MAX_WORD_CHARS`),
    /// and adapters may cap `limit` (`pulse_search::MAX_RESULTS`), to bound
    /// the work a single query can cause.
    async fn search(&self, query: &str, limit: u32) -> CoreResult<Vec<SearchHit>>;
}
