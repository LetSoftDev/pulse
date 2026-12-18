-- Milestone 2.5: the attachment cache (spec §6). Once released, never edit
-- this file.
-- `blob_bytes` is the decoded size counted against the cache limit;
-- `blob_used_at` orders eviction, least recently used first.
ALTER TABLE attachments ADD COLUMN blob_bytes INTEGER NOT NULL DEFAULT 0
    CHECK (blob_bytes >= 0);
ALTER TABLE attachments ADD COLUMN blob_used_at INTEGER;
CREATE INDEX attachments_cached ON attachments (blob_used_at) WHERE blob_id IS NOT NULL;
