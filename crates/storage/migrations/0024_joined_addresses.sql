-- Addresses of one person that the user joined, on every account (ADR 0036):
-- their direct conversations have the key of `main`, which is never an
-- `address` itself. The rowid keeps the order they were joined in.
-- Once released, never edit this file.
CREATE TABLE joined_addresses (
    address TEXT PRIMARY KEY,
    main TEXT NOT NULL
) STRICT;

CREATE INDEX joined_addresses_by_main ON joined_addresses (main);

-- Which address of the person a draft goes to; NULL for the one the
-- conversation goes on with.
ALTER TABLE drafts ADD COLUMN to_address TEXT;
