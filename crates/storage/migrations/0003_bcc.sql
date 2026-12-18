-- Milestone 2.3: blind copy recipients (`Message::bcc`), known only for
-- the owner's own messages. `message_recipients.role` gains 'bcc'; SQLite
-- cannot change a CHECK, so the table is rebuilt. It has no children, no
-- triggers and no index of its own besides the primary key.
-- Once released, never edit this file.
CREATE TABLE message_recipients_new (
    message_seq INTEGER NOT NULL REFERENCES messages(seq) ON DELETE CASCADE,
    role        TEXT NOT NULL CHECK (role IN ('to', 'cc', 'bcc')),
    position    INTEGER NOT NULL,
    address     TEXT NOT NULL,
    name        TEXT,
    PRIMARY KEY (message_seq, role, position)
) STRICT;

INSERT INTO message_recipients_new (message_seq, role, position, address, name)
    SELECT message_seq, role, position, address, name FROM message_recipients;

DROP TABLE message_recipients;

ALTER TABLE message_recipients_new RENAME TO message_recipients;
