-- SPDX-License-Identifier: AGPL-3.0-only
-- The hours in which a room got events, until the round has purged them: a round asks
-- Synapse only about the rooms where some came due. ``hour`` is the hour's number since
-- the Unix epoch, by this server's clock.
CREATE TABLE usir_retention_hours (
    room_id TEXT NOT NULL,
    hour BIGINT NOT NULL,
    PRIMARY KEY (room_id, hour)
);
