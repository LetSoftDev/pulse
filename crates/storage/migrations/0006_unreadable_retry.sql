-- Milestone 2.4: mail the server did not send (`unavailable`) is retried
-- within minutes and uses up no tries, so its `attempts` may be 0; and a
-- record remembers whether it was found among arriving mail (`arrived`),
-- so the message notifies when it is finally fetched.
-- Once released, never edit this file.

-- SQLite cannot change a CHECK constraint in place: the table is rebuilt.
-- Nothing references it, so the foreign keys stay valid throughout.
CREATE TABLE unreadable_messages_new (
    account_id  TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    folder      TEXT NOT NULL,
    uidvalidity INTEGER NOT NULL,
    uid         INTEGER NOT NULL,
    reason      TEXT NOT NULL
        CHECK (reason IN ('refused_by_server', 'not_parseable', 'unavailable')),
    found_at    INTEGER NOT NULL,
    -- Failed fetches that blamed the message; the next try, NULL once the
    -- tries are used up (`UNREADABLE_RETRY_GAPS`).
    attempts      INTEGER NOT NULL CHECK (attempts >= 0),
    next_retry_at INTEGER,
    arrived       INTEGER NOT NULL DEFAULT 0 CHECK (arrived IN (0, 1)),
    PRIMARY KEY (account_id, folder, uidvalidity, uid)
) STRICT;

-- Records of unavailable mail counted their failures as tries before;
-- they start again with none, and are due a minute after they were found
-- (`UNAVAILABLE_RETRY_FIRST`), not on the old schedule of up to a day.
INSERT INTO unreadable_messages_new
    (account_id, folder, uidvalidity, uid, reason, found_at, attempts, next_retry_at)
SELECT account_id, folder, uidvalidity, uid, reason, found_at,
       CASE reason WHEN 'unavailable' THEN 0 ELSE attempts END,
       CASE reason
           WHEN 'unavailable' THEN min(coalesce(next_retry_at, found_at + 60000),
                                       found_at + 60000)
           ELSE next_retry_at
       END
FROM unreadable_messages;

DROP TABLE unreadable_messages;
ALTER TABLE unreadable_messages_new RENAME TO unreadable_messages;
