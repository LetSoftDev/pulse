-- Reminders: a chat waits in the archive until remind_at, then comes back
-- marked; local only, kept by an export. The first two columns are set or
-- neither; remind_came_at once it came back.
-- Once released, never edit this file.
ALTER TABLE conversations ADD COLUMN remind_at INTEGER;
ALTER TABLE conversations ADD COLUMN remind_set_at INTEGER
    CHECK ((remind_at IS NULL) = (remind_set_at IS NULL));
ALTER TABLE conversations ADD COLUMN remind_came_at INTEGER
    CHECK (remind_came_at IS NULL OR remind_at IS NOT NULL);

-- Matches the chat-list ORDER BY: a chat that came back stands by the time
-- it did.
DROP INDEX conversations_by_list;
CREATE INDEX conversations_by_list
    ON conversations (category, archived, pinned,
        max(coalesce(last_message_at, created_at),
            coalesce(remind_came_at, remind_at, last_message_at, created_at)));
CREATE INDEX conversations_waiting
    ON conversations (remind_at) WHERE remind_at IS NOT NULL AND archived = 1;

ALTER TABLE conversation_choices ADD COLUMN remind_at INTEGER;
ALTER TABLE conversation_choices ADD COLUMN remind_set_at INTEGER
    CHECK ((remind_at IS NULL) = (remind_set_at IS NULL));
ALTER TABLE conversation_choices ADD COLUMN remind_came_at INTEGER
    CHECK (remind_came_at IS NULL OR remind_at IS NOT NULL);
