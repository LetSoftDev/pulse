-- What the user knows about someone's key, and another one that came since
-- (ADR 0028).
-- Once released, never edit this file.

-- The date of the message that brought the key.
ALTER TABLE peer_keys ADD COLUMN since INTEGER NOT NULL DEFAULT 0;
UPDATE peer_keys SET since = first_seen;

ALTER TABLE peer_keys ADD COLUMN verified INTEGER NOT NULL DEFAULT 0
    CHECK (verified IN (0, 1));
-- The numbers of the keys the user decided against, with spaces between.
ALTER TABLE peer_keys ADD COLUMN declined TEXT NOT NULL DEFAULT '';

-- Other keys that came for a person, until the user decides; the question is
-- about the first.
CREATE TABLE offered_keys (
    account_id  TEXT NOT NULL,
    address     TEXT NOT NULL,
    position    INTEGER NOT NULL,
    public_key  BLOB NOT NULL,
    fingerprint TEXT NOT NULL,
    PRIMARY KEY (account_id, address, position),
    FOREIGN KEY (account_id, address) REFERENCES peer_keys (account_id, address)
        ON DELETE CASCADE
) STRICT, WITHOUT ROWID;
