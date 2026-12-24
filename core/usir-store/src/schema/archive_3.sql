-- SPDX-License-Identifier: AGPL-3.0-only
-- Version 3 of the archive's own tables: its files
-- (usir_types::archive::FileRecord). What is in them lies outside, in the
-- directory `files`, each under its ID.

CREATE TABLE archive_file (
    key INTEGER PRIMARY KEY,
    id TEXT NOT NULL UNIQUE,
    -- What its content is encrypted with.
    secret BLOB NOT NULL,
    -- How many bytes it has; NULL as long as some of them are missing.
    size INTEGER,
    -- What it belongs to: a message, and what it is to that ...
    conversation INTEGER,
    message TEXT,
    role TEXT,
    -- ... or nobody, as a copy with this name.
    copy TEXT,
    CHECK ((message IS NULL) = (copy IS NOT NULL)),
    CHECK ((message IS NULL) = (conversation IS NULL) AND (message IS NULL) = (role IS NULL)),
    FOREIGN KEY (conversation, message) REFERENCES archive_message (conversation, id) ON DELETE CASCADE
) STRICT;

-- A message has one small file and one that is not.
CREATE UNIQUE INDEX archive_file_message ON archive_file (conversation, message, role = 'small')
    WHERE message IS NOT NULL;

CREATE UNIQUE INDEX archive_file_copy ON archive_file (copy) WHERE copy IS NOT NULL;

-- What the modules still have to do with a file, as JSON.
CREATE TABLE archive_file_note (
    module TEXT NOT NULL,
    file INTEGER NOT NULL REFERENCES archive_file (key) ON DELETE CASCADE,
    value TEXT NOT NULL,
    PRIMARY KEY (module, file)
) STRICT, WITHOUT ROWID;

CREATE INDEX archive_file_note_file ON archive_file_note (file);
