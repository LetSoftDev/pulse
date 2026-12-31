-- Texts the user keeps to insert into messages. They belong to no account.
-- Once released, never edit this file.
CREATE TABLE templates (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    text TEXT NOT NULL
) STRICT;
