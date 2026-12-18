-- Milestone 3.2: categories restored by an import (ADR 0013, U26) for
-- conversations that do not exist yet. When sync, a send or "New chat"
-- creates a conversation with this key, it takes the category as a manual
-- one and the row is deleted. Once released, never edit this file.
CREATE TABLE conversation_choices (
    account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    key_kind   TEXT NOT NULL CHECK (key_kind IN ('direct', 'thread')),
    key_value  TEXT NOT NULL,   -- peer address | thread root Message-ID
    category   TEXT NOT NULL CHECK (category IN ('chat', 'other_mail', 'newsletter')),
    PRIMARY KEY (account_id, key_kind, key_value)
) STRICT;
