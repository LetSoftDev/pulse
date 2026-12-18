-- Milestone 2.5: accounts are deleted in batches (`delete_account_batch`).
-- `deleting` is set by `begin_account_deletion`: from then on the account
-- is left out of the account list, chat lists and search, and a deletion
-- that Pulse quit or crashed in is finished at the next start. Once
-- released, never edit this file.
ALTER TABLE accounts ADD COLUMN deleting INTEGER NOT NULL DEFAULT 0
    CHECK (deleting IN (0, 1));
