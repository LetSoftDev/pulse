-- Pinned and muted chats: set by hand, local only, kept by an export.
-- Once released, never edit this file.
ALTER TABLE conversations ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0
    CHECK (pinned IN (0, 1));
ALTER TABLE conversations ADD COLUMN muted INTEGER NOT NULL DEFAULT 0
    CHECK (muted IN (0, 1));

-- Matches the chat-list ORDER BY: pinned first, then newest.
DROP INDEX conversations_by_list;
CREATE INDEX conversations_by_list
    ON conversations (category, archived, pinned, coalesce(last_message_at, created_at));

-- A pending choice may now be a pin or a mute without a category.
CREATE TABLE new_conversation_choices (
    account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    key_kind   TEXT NOT NULL CHECK (key_kind IN ('direct', 'thread')),
    key_value  TEXT NOT NULL,   -- peer address | thread root Message-ID
    category   TEXT CHECK (category IN ('chat', 'other_mail', 'newsletter')),
    pinned     INTEGER NOT NULL CHECK (pinned IN (0, 1)),
    muted      INTEGER NOT NULL CHECK (muted IN (0, 1)),
    PRIMARY KEY (account_id, key_kind, key_value)
) STRICT;
INSERT INTO new_conversation_choices
    SELECT account_id, key_kind, key_value, category, 0, 0 FROM conversation_choices;
DROP TABLE conversation_choices;
ALTER TABLE new_conversation_choices RENAME TO conversation_choices;
