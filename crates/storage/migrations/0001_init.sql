-- Pulse schema v1. Every table is STRICT so wrong types fail loudly.
-- Ids are UUID strings; times are milliseconds since the Unix epoch.

CREATE TABLE accounts (
    id            TEXT PRIMARY KEY,
    address       TEXT NOT NULL UNIQUE,
    display_name  TEXT,
    provider      TEXT NOT NULL,
    imap_host     TEXT NOT NULL,
    imap_port     INTEGER NOT NULL,
    imap_security TEXT NOT NULL,
    smtp_host     TEXT NOT NULL,
    smtp_port     INTEGER NOT NULL,
    smtp_security TEXT NOT NULL,
    auth_kind     TEXT NOT NULL,
    auth_secret   TEXT NOT NULL,   -- keychain entry name, never the secret
    history_days  INTEGER,
    created_at    INTEGER NOT NULL
) STRICT;

CREATE TABLE contacts (
    id      TEXT PRIMARY KEY,
    address TEXT NOT NULL UNIQUE,
    name    TEXT
) STRICT;

CREATE TABLE conversations (
    id              TEXT PRIMARY KEY,
    account_id      TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    key_kind        TEXT NOT NULL,   -- 'direct' | 'thread'
    key_value       TEXT NOT NULL,   -- peer address | thread root Message-ID
    title           TEXT,
    category        TEXT NOT NULL,
    category_source TEXT NOT NULL,
    archived        INTEGER NOT NULL,
    created_at      INTEGER NOT NULL,
    last_message_at INTEGER,
    unread_count    INTEGER NOT NULL,
    message_count   INTEGER NOT NULL,
    has_direct      INTEGER NOT NULL,
    user_sent       INTEGER NOT NULL,
    UNIQUE (account_id, key_kind, key_value)
) STRICT;

CREATE INDEX conversations_by_list ON conversations (category, archived, last_message_at);

CREATE TABLE messages (
    seq               INTEGER PRIMARY KEY,   -- storage order; FTS rowid
    id                TEXT NOT NULL UNIQUE,
    account_id        TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    conversation_id   TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    message_id_header TEXT NOT NULL,
    in_reply_to       TEXT,
    references_list   TEXT NOT NULL,         -- Message-IDs joined by '\n'
    direction         TEXT NOT NULL,
    kind              TEXT NOT NULL,
    status            TEXT NOT NULL,
    from_address      TEXT NOT NULL,
    from_name         TEXT,
    date              INTEGER NOT NULL,
    subject           TEXT,
    body_text         TEXT NOT NULL,
    quoted_text       TEXT,
    body_html         TEXT,
    seen              INTEGER NOT NULL,
    UNIQUE (account_id, message_id_header)
) STRICT;

CREATE INDEX messages_by_conversation ON messages (conversation_id, date, seq);

CREATE TABLE message_recipients (
    message_seq INTEGER NOT NULL REFERENCES messages(seq) ON DELETE CASCADE,
    role        TEXT NOT NULL,      -- 'to' | 'cc'
    position    INTEGER NOT NULL,
    address     TEXT NOT NULL,
    name        TEXT,
    PRIMARY KEY (message_seq, role, position)
) STRICT;

CREATE TABLE message_locations (
    account_id  TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    folder      TEXT NOT NULL,
    uidvalidity INTEGER NOT NULL,
    uid         INTEGER NOT NULL,
    message_seq INTEGER NOT NULL REFERENCES messages(seq) ON DELETE CASCADE,
    PRIMARY KEY (account_id, folder, uidvalidity, uid)
) STRICT;

CREATE INDEX message_locations_by_message ON message_locations (message_seq);

CREATE TABLE attachments (
    id          TEXT PRIMARY KEY,
    message_seq INTEGER NOT NULL REFERENCES messages(seq) ON DELETE CASCADE,
    position    INTEGER NOT NULL,
    part_path   TEXT NOT NULL,
    file_name   TEXT NOT NULL,
    mime_type   TEXT NOT NULL,
    size        INTEGER NOT NULL,
    blob_id     TEXT
) STRICT;

CREATE INDEX attachments_by_message ON attachments (message_seq);

CREATE TABLE folder_cursors (
    account_id     TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    folder         TEXT NOT NULL,
    uidvalidity    INTEGER NOT NULL,
    high_uid       INTEGER NOT NULL,
    low_uid        INTEGER,
    backfill_done  INTEGER NOT NULL,
    highest_modseq INTEGER,
    PRIMARY KEY (account_id, folder)
) STRICT;

-- Full-text index over messages, inside the encrypted database (spec §2.1).
-- External content: the text is stored once, in `messages`; triggers keep
-- the index in step.
CREATE VIRTUAL TABLE messages_fts USING fts5 (
    subject,
    body_text,
    content = 'messages',
    content_rowid = 'seq',
    tokenize = 'unicode61 remove_diacritics 2'
);

CREATE TRIGGER messages_fts_insert AFTER INSERT ON messages BEGIN
    INSERT INTO messages_fts (rowid, subject, body_text)
    VALUES (new.seq, new.subject, new.body_text);
END;

CREATE TRIGGER messages_fts_delete AFTER DELETE ON messages BEGIN
    INSERT INTO messages_fts (messages_fts, rowid, subject, body_text)
    VALUES ('delete', old.seq, old.subject, old.body_text);
END;

CREATE TRIGGER messages_fts_update AFTER UPDATE OF subject, body_text ON messages BEGIN
    INSERT INTO messages_fts (messages_fts, rowid, subject, body_text)
    VALUES ('delete', old.seq, old.subject, old.body_text);
    INSERT INTO messages_fts (rowid, subject, body_text)
    VALUES (new.seq, new.subject, new.body_text);
END;
