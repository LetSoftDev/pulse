//! Full-text search (FR-05).

use std::fmt;

use async_trait::async_trait;

use crate::{AccountId, ConversationId, CoreResult, EmailAddress, Mailbox, MessageId, Timestamp};

/// Whose messages a search looks through.
///
/// `Debug` is safe to log: [`EmailAddress`]'s redacts the address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SearchFrom {
    /// The user's own, from any account.
    Me,
    /// Those this address sent.
    Sender(EmailAddress),
}

/// What to search for. Build it with [`SearchQuery::new`], the `in_` /
/// `with_` methods and, for the filters, the fields.
///
/// `Debug` hides the text: people search for names and addresses.
#[derive(Clone, PartialEq, Eq)]
pub struct SearchQuery {
    /// What the user typed.
    pub text: String,
    /// Only messages of this account; `None` searches every account.
    pub account: Option<AccountId>,
    /// Only messages of this conversation; `None` searches every
    /// conversation. `limit` then counts only this conversation's hits.
    pub conversation: Option<ConversationId>,
    /// Only messages of this author; `None` for everyone's.
    pub from: Option<SearchFrom>,
    /// Only messages of this moment or later.
    pub after: Option<Timestamp>,
    /// Only messages earlier than this moment.
    pub before: Option<Timestamp>,
    /// Only messages with attachments.
    pub with_files: bool,
    /// Only messages with the user's star. Such a search needs no words.
    pub starred: bool,
    /// Only the newest hit of every conversation; `limit` then counts
    /// conversations, so one that is full of hits hides no other.
    pub newest_per_chat: bool,
    /// Maximum number of hits; adapters may cap it further.
    pub limit: u32,
}

impl SearchQuery {
    /// Hits returned when the caller does not choose a limit.
    pub const DEFAULT_LIMIT: u32 = 50;

    /// A search for `text` across every account.
    #[must_use]
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            account: None,
            conversation: None,
            from: None,
            after: None,
            before: None,
            with_files: false,
            starred: false,
            newest_per_chat: false,
            limit: Self::DEFAULT_LIMIT,
        }
    }

    /// The same search limited to `account`.
    #[must_use]
    pub const fn in_account(mut self, account: AccountId) -> Self {
        self.account = Some(account);
        self
    }

    /// The same search limited to `conversation` (search inside a chat).
    #[must_use]
    pub const fn in_conversation(mut self, conversation: ConversationId) -> Self {
        self.conversation = Some(conversation);
        self
    }

    /// The same search with one hit, the newest, for every conversation.
    #[must_use]
    pub const fn newest_per_chat(mut self) -> Self {
        self.newest_per_chat = true;
        self
    }

    /// The same search returning at most `limit` hits.
    #[must_use]
    pub const fn with_limit(mut self, limit: u32) -> Self {
        self.limit = limit;
        self
    }
}

impl fmt::Debug for SearchQuery {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SearchQuery")
            .field("account", &self.account)
            .field("conversation", &self.conversation)
            .field("from", &self.from)
            .field("after", &self.after)
            .field("before", &self.before)
            .field("with_files", &self.with_files)
            .field("starred", &self.starred)
            .field("newest_per_chat", &self.newest_per_chat)
            .field("limit", &self.limit)
            .finish_non_exhaustive()
    }
}

/// One search result.
#[derive(Clone, PartialEq, Eq)]
pub struct SearchHit {
    /// The matching message.
    pub message_id: MessageId,
    /// Its conversation.
    pub conversation_id: ConversationId,
    /// Its account, so a search across accounts can say where a hit is.
    pub account_id: AccountId,
    /// Plain text taken from the message, untrusted: render it as text,
    /// never as HTML. Highlighting, when added, will come as match ranges,
    /// not markup.
    pub snippet: String,
    /// Message date.
    pub date: Timestamp,
}

impl SearchHit {
    /// The snippet of a message that no word found: how its text starts, or
    /// its subject if there is none; empty without both.
    #[must_use]
    pub fn start_of(body: &str, subject: Option<&str>) -> String {
        const LIMIT: usize = 200;
        let texts = [body.trim(), subject.unwrap_or_default().trim()];
        let text = texts.into_iter().find(|text| !text.is_empty());
        text.unwrap_or_default().chars().take(LIMIT).collect()
    }
}

impl fmt::Debug for SearchHit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SearchHit")
            .field("message_id", &self.message_id)
            .field("conversation_id", &self.conversation_id)
            .field("account_id", &self.account_id)
            .finish_non_exhaustive()
    }
}

/// Searches stored messages. Indexing is the store's job (spec §2.1).
/// Contract: `pulse_core::testing::contract::search`.
#[async_trait]
pub trait SearchIndex: Send + Sync {
    /// Messages matching every word of `query.text` (prefix match, case
    /// ignored, Latin diacritics ignored, and the letters of
    /// [`SEARCH_FOLDS`](crate::rules::SEARCH_FOLDS) folded, so `отчет`
    /// finds `Отчёт`) and every filter `query` sets, newest first, at most
    /// `query.limit` of those; of each conversation
    /// only the newest if `query.newest_per_chat`. A query without words
    /// returns nothing, unless it asks for the starred messages: then every
    /// one of them counts, with [`SearchHit::start_of`] as its snippet.
    ///
    /// Queries are bounded: only the first words count and each is cut short
    /// (see `pulse_search::MAX_TERMS` and `pulse_search::MAX_WORD_CHARS`),
    /// and adapters may cap `limit` (`pulse_search::MAX_RESULTS`), to bound
    /// the work a single query can cause.
    async fn search(&self, query: &SearchQuery) -> CoreResult<Vec<SearchHit>>;

    /// Who sent the messages `query` matches whoever wrote them
    /// (`query.from` is ignored) and however many there are: at most
    /// `limit` senders, the one with the most messages first, each with the
    /// name in their newest one. Without the user, who can always be asked
    /// for ([`SearchFrom::Me`]).
    async fn senders(&self, query: &SearchQuery, limit: u32) -> CoreResult<Vec<Mailbox>>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_debug_hides_the_text() {
        let query = SearchQuery::new("anna@pulse.example contract").with_limit(5);
        let debug = format!("{query:?}");
        assert!(!debug.contains("anna"), "{debug}");
        assert!(!debug.contains("contract"), "{debug}");
        assert!(debug.contains('5'), "{debug}");
    }

    #[test]
    fn debug_hides_text_and_shows_filters() {
        let conversation = ConversationId::new();
        let mut query = SearchQuery::new("anna@pulse.example")
            .in_account(AccountId::new())
            .in_conversation(conversation);
        let boris = EmailAddress::parse("boris@pulse.example").unwrap();
        query.from = Some(SearchFrom::Sender(boris));
        let debug = format!("{query:?}");
        assert!(!debug.contains("anna"), "{debug}");
        assert!(!debug.contains("boris"), "{debug}");
        assert!(debug.contains("Sender"), "{debug}");
        assert!(debug.contains("account: Some"), "{debug}");
        assert!(debug.contains(&format!("{conversation:?}")), "{debug}");
    }

    #[test]
    fn hit_debug_hides_the_snippet() {
        let hit = SearchHit {
            message_id: MessageId::new(),
            conversation_id: ConversationId::new(),
            account_id: AccountId::new(),
            snippet: "Anna's salary".into(),
            date: Timestamp::from_millis(1),
        };
        let debug = format!("{hit:?}");
        assert!(!debug.contains("Anna"), "{debug}");
        assert!(debug.contains("account_id"), "{debug}");
    }

    #[test]
    fn builder_sets_account_and_limit() {
        let account = AccountId::new();
        let query = SearchQuery::new("x").in_account(account).with_limit(3);
        assert_eq!(query.account, Some(account));
        assert_eq!(query.limit, 3);
        assert_eq!(SearchQuery::new("x").limit, SearchQuery::DEFAULT_LIMIT);
    }
}
