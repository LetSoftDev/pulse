-- Send later: when the user wants the message to go out; null for one sent
-- at once. next_attempt_at says when the worker looks at it next.
-- Once released, never edit this file.
ALTER TABLE outbox_jobs ADD COLUMN send_at INTEGER;
