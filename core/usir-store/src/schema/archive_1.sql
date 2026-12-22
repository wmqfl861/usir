-- SPDX-License-Identifier: AGPL-3.0-only
-- Version 1 of the archive's own tables.

CREATE TABLE archive_conversation (
    key INTEGER PRIMARY KEY,
    id TEXT NOT NULL UNIQUE,
    kind TEXT NOT NULL,
    room_id TEXT,
    last_activity INTEGER NOT NULL,
    data TEXT NOT NULL,
    unread INTEGER NOT NULL DEFAULT 0
) STRICT;

-- Stored in the order of the timeline, so a window is one stretch of the
-- file; `conversation` is the short key of the conversation.
CREATE TABLE archive_message (
    conversation INTEGER NOT NULL REFERENCES archive_conversation (key) ON DELETE CASCADE,
    timestamp INTEGER NOT NULL,
    id TEXT NOT NULL,
    sender TEXT NOT NULL,
    event_id TEXT,
    content TEXT NOT NULL,
    PRIMARY KEY (conversation, timestamp, id)
) STRICT, WITHOUT ROWID;

CREATE UNIQUE INDEX archive_message_id ON archive_message (conversation, id);

CREATE TABLE archive_setting (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
) STRICT, WITHOUT ROWID;

CREATE TABLE archive_record (
    module TEXT NOT NULL,
    key TEXT NOT NULL,
    value BLOB NOT NULL,
    PRIMARY KEY (module, key)
) STRICT;
