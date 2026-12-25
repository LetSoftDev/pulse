-- What the user typed for a message that is not sent yet: taking it back
-- returns exactly that. Null for a forward and for older jobs.
-- Once released, never edit this file.
ALTER TABLE outbox_jobs ADD COLUMN typed_text TEXT;
ALTER TABLE outbox_jobs ADD COLUMN typed_reply_to TEXT
    REFERENCES messages(id) ON DELETE SET NULL;
