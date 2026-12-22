-- SPDX-License-Identifier: AGPL-3.0-only
-- A file goes when the message it was confirmed with is deleted
-- (usir_synapse.media.deletions). checked_ts is when this server last looked whether
-- that event was deleted without its noticing: null for a claim without an event to
-- look at, which is one not confirmed, a profile picture, or a DM file, whose room is
-- not stored.
ALTER TABLE usir_media_claims ADD COLUMN checked_ts BIGINT;
UPDATE usir_media_claims SET checked_ts = confirmed_ts
    WHERE event_id IS NOT NULL AND category <> 'dm';
CREATE INDEX usir_media_claims_event ON usir_media_claims (event_id);
CREATE INDEX usir_media_claims_checked ON usir_media_claims (checked_ts);
