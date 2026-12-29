-- The user's other addresses and the signature (ADR 0031). The addresses are
-- one per line, in the order they were given: they are only ever read and
-- written together with their account.
-- Once released, never edit this file.
ALTER TABLE accounts ADD COLUMN aliases TEXT NOT NULL DEFAULT '';
ALTER TABLE accounts ADD COLUMN signature TEXT;

-- The address chosen for a draft; null for the usual one.
ALTER TABLE drafts ADD COLUMN from_address TEXT;
-- Whether the user took the signature off.
ALTER TABLE drafts ADD COLUMN unsigned INTEGER NOT NULL DEFAULT 0
    CHECK (unsigned IN (0, 1));
-- The same for what was typed for a message that is not sent yet.
ALTER TABLE outbox_jobs ADD COLUMN typed_unsigned INTEGER NOT NULL DEFAULT 0
    CHECK (typed_unsigned IN (0, 1));
