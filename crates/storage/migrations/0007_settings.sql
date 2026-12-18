-- Milestone 2.4: the user's settings, one row per setting. A missing row
-- means "the default": adding a setting needs no migration.
-- Once released, never edit this file.
CREATE TABLE settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
) STRICT;
