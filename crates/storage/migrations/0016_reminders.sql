-- Reminders: a chat waits in the archive until remind_at, then comes back
-- marked; local only, kept by an export. Both columns are set or neither.
-- Once released, never edit this file.
ALTER TABLE conversations ADD COLUMN remind_at INTEGER;
ALTER TABLE conversations ADD COLUMN remind_set_at INTEGER
    CHECK ((remind_at IS NULL) = (remind_set_at IS NULL));

-- Matches the chat-list ORDER BY: a chat that came back stands by the time
-- it did.
DROP INDEX conversations_by_list;
CREATE INDEX conversations_by_list
    ON conversations (category, archived, pinned,
        max(coalesce(last_message_at, created_at),
            coalesce(remind_at, last_message_at, created_at)));
CREATE INDEX conversations_waiting
    ON conversations (remind_at) WHERE remind_at IS NOT NULL AND archived = 1;

ALTER TABLE conversation_choices ADD COLUMN remind_at INTEGER;
ALTER TABLE conversation_choices ADD COLUMN remind_set_at INTEGER
    CHECK ((remind_at IS NULL) = (remind_set_at IS NULL));
