-- SPDX-License-Identifier: AGPL-3.0-only
-- File claims (usir_synapse.media): what the app declared about a file address it
-- reserved on this server, before uploading. state is declared, uploaded (the file
-- arrived with the declared size) or confirmed (bound to the event it was sent with).
-- category is chat, files or announcement (the channel the file is posted in), avatar
-- (the community's picture), dm or profile. space_id is set for community files,
-- channel_room_id for files in a channel. A claim counts towards the quotas from its
-- declaration until it is released or expires.
CREATE TABLE usir_media_claims (
    claim_id TEXT NOT NULL PRIMARY KEY,
    user_id TEXT NOT NULL,
    media_id TEXT NOT NULL,
    category TEXT NOT NULL,
    space_id TEXT,
    channel_key TEXT,
    channel_room_id TEXT,
    size BIGINT NOT NULL,
    state TEXT NOT NULL,
    declared_ts BIGINT NOT NULL,
    uploaded_ts BIGINT,
    confirmed_ts BIGINT,
    event_id TEXT
);
CREATE UNIQUE INDEX usir_media_claims_media ON usir_media_claims (media_id);
CREATE INDEX usir_media_claims_user ON usir_media_claims (user_id);
CREATE INDEX usir_media_claims_space ON usir_media_claims (space_id);

-- Uploads without a claim, the system category: deleted media.system_days after the
-- upload.
CREATE TABLE usir_media_system (
    media_id TEXT NOT NULL PRIMARY KEY,
    size BIGINT NOT NULL,
    uploaded_ts BIGINT NOT NULL
);
CREATE INDEX usir_media_system_uploaded ON usir_media_system (uploaded_ts);

-- Bytes of system-category uploads per account and day, for the daily limit. day is
-- the start of the day (in days of retention.day_ms), in milliseconds.
CREATE TABLE usir_media_system_usage (
    user_id TEXT NOT NULL,
    day_ts BIGINT NOT NULL,
    bytes BIGINT NOT NULL,
    PRIMARY KEY (user_id, day_ts)
);
