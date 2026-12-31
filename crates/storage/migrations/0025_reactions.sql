-- The emoji of a message that is a reaction (ADR 0038), space-separated;
-- NULL for every other one. Which message it is about is `in_reply_to`.
-- Once released, never edit this file.
ALTER TABLE messages ADD COLUMN reaction TEXT;

-- To find the reactions to a message; there are few among many messages.
CREATE INDEX messages_reactions ON messages (conversation_id, in_reply_to)
    WHERE reaction IS NOT NULL;
