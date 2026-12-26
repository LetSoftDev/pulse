-- Sending encrypted mail (ADR 0027): what the user chose for a conversation,
-- and who asks for encrypted mail.
-- Once released, never edit this file.

-- Null until the user, or a first encrypted message, decides.
ALTER TABLE conversations ADD COLUMN lock TEXT CHECK (lock IN ('closed', 'open'));
ALTER TABLE conversation_choices ADD COLUMN lock TEXT CHECK (lock IN ('closed', 'open'));

ALTER TABLE peer_keys ADD COLUMN asks INTEGER NOT NULL DEFAULT 0
    CHECK (asks IN (0, 1));

-- A chat with encrypted mail is closed from its first such message on, if the
-- account can encrypt; until now nobody wrote that down.
UPDATE conversations SET lock = 'closed'
WHERE account_id IN (SELECT account_id FROM own_keys)
  AND id IN (SELECT conversation_id FROM messages WHERE encryption IS NOT NULL);
