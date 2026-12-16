-- SPDX-License-Identifier: AGPL-3.0-only
-- Rooms of other servers' communities that this server holds a copy of, with their
-- space, as they were classified while a user of this server was in them. Synapse
-- drops the current state of a room once no user of this server is in it, and the
-- community's server removes every member before it deletes its rooms, so these rows
-- are what still says which community a copy belongs to once it was dissolved. A row
-- goes with its copy.
CREATE TABLE usir_retention_copies (
    room_id TEXT NOT NULL PRIMARY KEY,
    space_id TEXT NOT NULL,
    seen_ts BIGINT NOT NULL
);
CREATE INDEX usir_retention_copies_space ON usir_retention_copies (space_id);

-- Other servers' communities whose dissolution reached this server, until no copy of
-- their rooms is left here.
CREATE TABLE usir_retention_dissolved (
    space_id TEXT NOT NULL PRIMARY KEY,
    dissolved_ts BIGINT NOT NULL
);
