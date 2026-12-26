-- Whether an encrypted answer may repeat an encrypted message (ADR 0029). What
-- was read before was not checked for that, so it may not.
-- Once released, never edit this file.
ALTER TABLE messages ADD COLUMN quotable INTEGER NOT NULL DEFAULT 0
    CHECK (quotable IN (0, 1));
