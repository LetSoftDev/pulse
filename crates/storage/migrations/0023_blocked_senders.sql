-- The senders the user blocked, on every account (ADR 0034). What follows
-- for a conversation is in its `archived` column.
-- Once released, never edit this file.
CREATE TABLE blocked_senders (
    address TEXT PRIMARY KEY
) STRICT;
