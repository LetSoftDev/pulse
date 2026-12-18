-- Milestone 2.3: drafts (ADR 0009). One per conversation: what the
-- composer holds. A draft is not a message: it has no Message-ID, no
-- status and is not searchable, so `messages` stays as it is.
-- Once released, never edit this file.
CREATE TABLE drafts (
    conversation_id TEXT PRIMARY KEY,
    account_id      TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    body_text       TEXT NOT NULL,
    -- The message being replied to; the reply bar disappears when it does.
    reply_to        TEXT REFERENCES messages(id) ON DELETE SET NULL,
    updated_at      INTEGER NOT NULL,
    FOREIGN KEY (conversation_id, account_id)
        REFERENCES conversations (id, account_id) ON DELETE CASCADE
) STRICT;

-- Files attached to a draft. The content is an encrypted blob; deleting
-- the draft (or its conversation or account) leaves the blob for the
-- caller (`delete_draft`, `delete_account`) or the orphan GC.
CREATE TABLE draft_attachments (
    conversation_id TEXT NOT NULL REFERENCES drafts(conversation_id) ON DELETE CASCADE,
    position        INTEGER NOT NULL,
    file_name       TEXT NOT NULL,
    mime_type       TEXT NOT NULL,
    size            INTEGER NOT NULL CHECK (size >= 0),
    blob_id         TEXT NOT NULL,
    PRIMARY KEY (conversation_id, position)
) STRICT;

-- Blind copy recipients the user added to a draft (`Draft::bcc`).
CREATE TABLE draft_bcc (
    conversation_id TEXT NOT NULL REFERENCES drafts(conversation_id) ON DELETE CASCADE,
    position        INTEGER NOT NULL,
    address         TEXT NOT NULL,
    name            TEXT,
    PRIMARY KEY (conversation_id, position)
) STRICT;
