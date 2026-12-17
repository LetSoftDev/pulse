-- Pulse schema v2 (milestone 2.1, "Mail data"). Each section belongs to
-- one task of the M2.1 plan; the file is unreleased until that plan is
-- merged, so tasks append to it. After release, never edit it again.

-- [plan:fold]
-- Search folding (ADR 0005). The index is fed from a view that folds the
-- text with `pulse_fold` (`ё` -> `е`, Greek accents removed), a function
-- that pulse-storage registers on every connection (src/search_fold.rs).
-- Because the view is the index's external content, index and content
-- always agree, so FTS5 `rebuild` and `integrity-check` keep working.
-- Folding inside the triggers alone would break both.

DROP TRIGGER messages_fts_insert;
DROP TRIGGER messages_fts_delete;
DROP TRIGGER messages_fts_update;
DROP TABLE messages_fts;

CREATE VIEW messages_search (seq, subject, body_text) AS
    SELECT seq, pulse_fold(subject), pulse_fold(body_text) FROM messages;

-- Same tokenizer as migration 0001, including the five bidi separators
-- (invisible; a schema test checks they are present).
CREATE VIRTUAL TABLE messages_fts USING fts5 (
    subject,
    body_text,
    content = 'messages_search',
    content_rowid = 'seq',
    tokenize = 'unicode61 remove_diacritics 2 separators ؜⁦⁧⁨⁩'
);

INSERT INTO messages_fts (messages_fts, rank) VALUES ('secure-delete', 1);

-- The triggers read rows through the view, so the folding lives in one
-- place. A BEFORE trigger sees the row before it changes; these only write
-- to the index, never to `messages`, which SQLite allows.
CREATE TRIGGER messages_fts_insert AFTER INSERT ON messages BEGIN
    INSERT INTO messages_fts (rowid, subject, body_text)
    SELECT seq, subject, body_text FROM messages_search WHERE seq = new.seq;
END;

CREATE TRIGGER messages_fts_delete BEFORE DELETE ON messages BEGIN
    INSERT INTO messages_fts (messages_fts, rowid, subject, body_text)
    SELECT 'delete', seq, subject, body_text FROM messages_search WHERE seq = old.seq;
END;

CREATE TRIGGER messages_fts_update_old BEFORE UPDATE OF subject, body_text ON messages BEGIN
    INSERT INTO messages_fts (messages_fts, rowid, subject, body_text)
    SELECT 'delete', seq, subject, body_text FROM messages_search WHERE seq = old.seq;
END;

CREATE TRIGGER messages_fts_update_new AFTER UPDATE OF subject, body_text ON messages BEGIN
    INSERT INTO messages_fts (rowid, subject, body_text)
    SELECT seq, subject, body_text FROM messages_search WHERE seq = new.seq;
END;

-- Index the mail stored before this migration.
INSERT INTO messages_fts (messages_fts) VALUES ('rebuild');
-- [/plan:fold]

-- [plan:login]
-- The user name for IMAP/SMTP when it is not the address (`Account::login`);
-- NULL logs in with the address.
ALTER TABLE accounts ADD COLUMN login TEXT;
-- [/plan:login]

-- [plan:folders]
-- The folder list of each account as last discovered, with what each
-- folder is for (`FolderRole`). At most one folder per role, so "the Sent
-- folder" is never ambiguous.
CREATE TABLE folders (
    account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    name       TEXT NOT NULL,
    role       TEXT CHECK (role IN ('inbox', 'sent', 'all', 'drafts', 'archive', 'trash', 'junk')),
    PRIMARY KEY (account_id, name)
) STRICT;

CREATE UNIQUE INDEX folders_one_per_role ON folders (account_id, role) WHERE role IS NOT NULL;
-- [/plan:folders]
