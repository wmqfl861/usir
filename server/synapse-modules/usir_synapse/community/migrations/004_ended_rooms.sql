-- SPDX-License-Identifier: AGPL-3.0-only
-- Since when nothing is left to do for the room of a removed channel, or for any room of
-- a dissolved community, but to delete it, which happens later (deleted_ts): a phone
-- learns only from a space that is still there that the community was dissolved. NULL
-- for the rooms that earlier versions deleted at once.
ALTER TABLE usir_community_channels ADD COLUMN ended_ts BIGINT;
ALTER TABLE usir_community_spaces ADD COLUMN ended_ts BIGINT;
ALTER TABLE usir_community_spaces ADD COLUMN deleted_ts BIGINT;
