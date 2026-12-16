-- SPDX-License-Identifier: AGPL-3.0-only
-- Communities whose space this server's service account created: their reconciler
-- runs here (usir_synapse.community). state is creating, active, dissolving or
-- dissolved. owner is the accepted owner. encrypted stays true once the community
-- used an encrypted join mode: it never becomes open again.
CREATE TABLE usir_community_spaces (
    space_id TEXT NOT NULL PRIMARY KEY,
    owner TEXT NOT NULL,
    state TEXT NOT NULL,
    encrypted BOOLEAN NOT NULL,
    created_ts BIGINT NOT NULL,
    updated_ts BIGINT NOT NULL
);
CREATE INDEX usir_community_spaces_owner ON usir_community_spaces (owner);

-- The accepted desired state: for each event type and state key, the event that
-- took effect last and its content as JSON.
CREATE TABLE usir_community_accepted (
    space_id TEXT NOT NULL,
    event_type TEXT NOT NULL,
    state_key TEXT NOT NULL,
    event_id TEXT NOT NULL,
    content TEXT NOT NULL,
    accepted_ts BIGINT NOT NULL,
    PRIMARY KEY (space_id, event_type, state_key)
);

-- Desired-state events the reconciler checked and left without effect.
CREATE TABLE usir_community_rejected (
    space_id TEXT NOT NULL,
    event_id TEXT NOT NULL,
    event_type TEXT NOT NULL,
    state_key TEXT NOT NULL,
    reason TEXT NOT NULL,
    rejected_ts BIGINT NOT NULL,
    PRIMARY KEY (space_id, event_id)
);

-- Channel rooms. A row is written before its room is created; room_id is filled in
-- while Synapse creates the room, so a restart in between finds it again.
-- created_by is the channel-list event that added the channel. removed_ts is set
-- when the channel left the list, deleted_ts once its room is gone.
CREATE TABLE usir_community_channels (
    channel_id TEXT NOT NULL PRIMARY KEY,
    space_id TEXT NOT NULL,
    channel_key TEXT NOT NULL,
    kind TEXT NOT NULL,
    room_id TEXT,
    created_by TEXT NOT NULL,
    created_ts BIGINT NOT NULL,
    removed_ts BIGINT,
    deleted_ts BIGINT
);
CREATE INDEX usir_community_channels_space ON usir_community_channels (space_id);
CREATE UNIQUE INDEX usir_community_channels_room ON usir_community_channels (room_id);
