-- Stars (ADR 0040): the user's own on a message, and for every server copy
-- the same two things as for its read mark (ADR 0016): whether the star
-- waits to be pushed, and the \Flagged flag the server last had there
-- (NULL: not known). Forgetting each folder's HIGHESTMODSEQ makes the next
-- pass read the flags of its newest messages once more, which brings the
-- stars they have already. Once released, never edit this file.
ALTER TABLE messages ADD COLUMN starred INTEGER NOT NULL DEFAULT 0
    CHECK (starred IN (0, 1));
ALTER TABLE message_locations ADD COLUMN star_pending INTEGER NOT NULL DEFAULT 0
    CHECK (star_pending IN (0, 1));
ALTER TABLE message_locations ADD COLUMN server_starred INTEGER
    CHECK (server_starred IN (0, 1));
CREATE INDEX message_locations_star_pending ON message_locations (account_id)
    WHERE star_pending = 1;
CREATE INDEX messages_starred ON messages (date) WHERE starred = 1;
UPDATE folder_cursors SET highest_modseq = NULL;
