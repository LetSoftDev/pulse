-- Milestone 2.3, sync: messages too large to fetch whole, and messages
-- the sync engine could not read. Once released, never edit this file.

-- Set when the message was too large to fetch whole
-- (`Message::partial`): the body came from its text part, the attachments
-- from the server's part list.
ALTER TABLE messages ADD COLUMN partial INTEGER NOT NULL DEFAULT 0
    CHECK (partial IN (0, 1));

-- Server messages Pulse could not read (`UnreadableMessage`): the server
-- refused to send them, or they are not mail Pulse can parse. Recorded so
-- the folder's sync moves on and the user can open them elsewhere.
-- Dropped with the folder's locations when its UIDVALIDITY changes.
CREATE TABLE unreadable_messages (
    account_id  TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    folder      TEXT NOT NULL,
    uidvalidity INTEGER NOT NULL,
    uid         INTEGER NOT NULL,
    reason      TEXT NOT NULL
        CHECK (reason IN ('refused_by_server', 'not_parseable', 'unavailable')),
    found_at    INTEGER NOT NULL,
    -- Failed fetches so far; the next try, NULL once the tries are used up
    -- (`UNREADABLE_RETRY_GAPS`).
    attempts      INTEGER NOT NULL CHECK (attempts >= 1),
    next_retry_at INTEGER,
    PRIMARY KEY (account_id, folder, uidvalidity, uid)
) STRICT;
