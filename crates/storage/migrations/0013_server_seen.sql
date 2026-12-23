-- Two-way read marks (ADR 0016): the \Seen flag the server last had at
-- each location, so that only a change of it is taken over. NULL: not
-- known. Rows stored before this migration start unknown, and forgetting
-- each folder's HIGHESTMODSEQ makes the next pass read the flags of its
-- newest messages once more, which fills them in. Once released, never
-- edit this file.
ALTER TABLE message_locations ADD COLUMN server_seen INTEGER
    CHECK (server_seen IN (0, 1));
UPDATE folder_cursors SET highest_modseq = NULL;
