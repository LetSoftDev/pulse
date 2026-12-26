-- End-to-end encryption (ADR 0025): how an encrypted message was read, the
-- user's own key and the keys of the people who write.
-- Once released, never edit this file.
ALTER TABLE messages ADD COLUMN encryption TEXT
    CHECK (encryption IN ('no_key', 'not_loaded', 'damaged',
        'unsigned', 'signed', 'unknown_signer', 'bad_signature'));
-- SHA-256 of what was decrypted: files are fetched later, and must come from
-- the same content.
ALTER TABLE messages ADD COLUMN content_digest BLOB
    CHECK (length(content_digest) = 32);

-- The secret half is in the OS keychain, never here.
CREATE TABLE own_keys (
    account_id  TEXT PRIMARY KEY REFERENCES accounts (id) ON DELETE CASCADE,
    public_key  BLOB NOT NULL,
    fingerprint TEXT NOT NULL,
    created_at  INTEGER NOT NULL
) STRICT;

-- The first key seen for an address; a later one does not replace it.
CREATE TABLE peer_keys (
    account_id  TEXT NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    address     TEXT NOT NULL,
    public_key  BLOB NOT NULL,
    fingerprint TEXT NOT NULL,
    first_seen  INTEGER NOT NULL,
    PRIMARY KEY (account_id, address)
) STRICT, WITHOUT ROWID;

-- Encrypted mail stored so far is an empty message with two files, its
-- envelope: PGP/MIME always begins with a part of this type (RFC 3156).
UPDATE messages SET encryption = iif(partial, 'not_loaded', 'no_key')
    WHERE seq IN (SELECT message_seq FROM attachments
        WHERE part_path = '1' AND mime_type = 'application/pgp-encrypted')
    AND body_text = '' AND body_html IS NULL
    AND (SELECT count(*) FROM attachments WHERE message_seq = seq) <= 2;
-- Files already downloaded are deleted at the next start, as any that
-- nothing refers to.
DELETE FROM attachments
    WHERE message_seq IN (SELECT seq FROM messages WHERE encryption IS NOT NULL);
