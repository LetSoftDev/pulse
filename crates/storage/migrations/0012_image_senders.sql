-- Senders whose remote images load without asking in "Show original": the
-- user chose so for this account. Once released, never edit this file.
CREATE TABLE image_senders (
    account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    address    TEXT NOT NULL,
    PRIMARY KEY (account_id, address)
) STRICT;
