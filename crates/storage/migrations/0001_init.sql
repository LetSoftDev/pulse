-- Pulse schema v1. Every table is STRICT so wrong types fail loudly.
-- Ids are UUID strings; times are milliseconds since the Unix epoch.

CREATE TABLE accounts (
    id            TEXT PRIMARY KEY,
    address       TEXT NOT NULL UNIQUE,
    display_name  TEXT,
    provider      TEXT NOT NULL CHECK (provider IN ('gmail', 'outlook', 'generic')),
    imap_host     TEXT NOT NULL,
    imap_port     INTEGER NOT NULL,
    imap_security TEXT NOT NULL CHECK (imap_security IN ('tls', 'starttls')),
    smtp_host     TEXT NOT NULL,
    smtp_port     INTEGER NOT NULL,
    smtp_security TEXT NOT NULL CHECK (smtp_security IN ('tls', 'starttls')),
    auth_kind     TEXT NOT NULL CHECK (auth_kind IN ('password', 'oauth2')),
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
    key_kind        TEXT NOT NULL CHECK (key_kind IN ('direct', 'thread')),
    key_value       TEXT NOT NULL,   -- peer address | thread root Message-ID
    title           TEXT,
    category        TEXT NOT NULL CHECK (category IN ('chat', 'other_mail', 'newsletter')),
    category_source TEXT NOT NULL CHECK (category_source IN ('auto', 'manual')),
    archived        INTEGER NOT NULL CHECK (archived IN (0, 1)),
    created_at      INTEGER NOT NULL,
    last_message_at INTEGER,
    unread_count    INTEGER NOT NULL,
    message_count   INTEGER NOT NULL,
    has_direct      INTEGER NOT NULL CHECK (has_direct IN (0, 1)),
    user_sent       INTEGER NOT NULL CHECK (user_sent IN (0, 1)),
    UNIQUE (account_id, key_kind, key_value),
    -- Lets `messages` reference (conversation, account) together, so a
    -- message can never point at a conversation of another account.
    UNIQUE (id, account_id)
) STRICT;

-- Matches the chat-list ORDER BY COALESCE(last_message_at, created_at).
CREATE INDEX conversations_by_list
    ON conversations (category, archived, coalesce(last_message_at, created_at));

-- Looks up conversations by peer address. First user: pruning contacts that
-- no conversation references any more when an account is deleted.
CREATE INDEX conversations_by_peer ON conversations (key_value) WHERE key_kind = 'direct';

CREATE TABLE messages (
    seq               INTEGER PRIMARY KEY,   -- storage order; FTS rowid
    id                TEXT NOT NULL UNIQUE,
    account_id        TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    conversation_id   TEXT NOT NULL,
    message_id_header TEXT NOT NULL,
    in_reply_to       TEXT,
    references_list   TEXT NOT NULL,         -- Message-IDs joined by '\n'
    direction         TEXT NOT NULL CHECK (direction IN ('in', 'out')),
    kind              TEXT NOT NULL CHECK (kind IN ('direct', 'multi', 'bulk')),
    status            TEXT NOT NULL CHECK (status IN ('received', 'sending', 'sent', 'failed', 'uncertain')),
    from_address      TEXT NOT NULL,
    from_name         TEXT,
    date              INTEGER NOT NULL,
    subject           TEXT,
    body_text         TEXT NOT NULL,
    quoted_text       TEXT,
    body_html         TEXT,
    seen              INTEGER NOT NULL CHECK (seen IN (0, 1)),
    UNIQUE (account_id, message_id_header),
    FOREIGN KEY (conversation_id, account_id)
        REFERENCES conversations (id, account_id) ON DELETE CASCADE
) STRICT;

CREATE INDEX messages_by_conversation ON messages (conversation_id, date, seq);

CREATE TABLE message_recipients (
    message_seq INTEGER NOT NULL REFERENCES messages(seq) ON DELETE CASCADE,
    role        TEXT NOT NULL CHECK (role IN ('to', 'cc')),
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
    blob_id     TEXT,
    UNIQUE (message_seq, position)
) STRICT;

CREATE TABLE folder_cursors (
    account_id     TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    folder         TEXT NOT NULL,
    uidvalidity    INTEGER NOT NULL,
    high_uid       INTEGER NOT NULL,
    low_uid        INTEGER,
    backfill_done  INTEGER NOT NULL CHECK (backfill_done IN (0, 1)),
    highest_modseq INTEGER,
    PRIMARY KEY (account_id, folder)
) STRICT;

-- Full-text index over messages, inside the encrypted database (spec §2.1).
-- External content: the text is stored once, in `messages`; triggers keep
-- the index in step.
-- `separators` lists five invisible bidi controls, written literally:
-- U+061C ARABIC LETTER MARK, U+2066 LEFT-TO-RIGHT ISOLATE, U+2067
-- RIGHT-TO-LEFT ISOLATE, U+2068 FIRST STRONG ISOLATE, U+2069 POP DIRECTIONAL
-- ISOLATE. SQLite's unicode61 treats them as letters (Unicode 6.1 tables), so
-- a name wrapped in isolates would not match a plain query. Do not strip them
-- (a unit test checks they are still present).
CREATE VIRTUAL TABLE messages_fts USING fts5 (
    subject,
    body_text,
    content = 'messages',
    content_rowid = 'seq',
    tokenize = 'unicode61 remove_diacritics 2 separators ؜⁦⁧⁨⁩'
);

-- FTS5 ignores PRAGMA secure_delete; without this, words of deleted mail
-- stay in the index.
INSERT INTO messages_fts (messages_fts, rank) VALUES ('secure-delete', 1);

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
