-- Milestone 2.5: read marks queued for the server. `mark_read` sets
-- `seen_pending` on every location of the messages it marks, in its own
-- transaction; the sync worker pushes `\Seen` and clears it, so a mark
-- made offline or before a quit is not lost. Once released, never edit
-- this file.
ALTER TABLE message_locations ADD COLUMN seen_pending INTEGER NOT NULL DEFAULT 0
    CHECK (seen_pending IN (0, 1));
CREATE INDEX message_locations_seen_pending ON message_locations (account_id)
    WHERE seen_pending = 1;
