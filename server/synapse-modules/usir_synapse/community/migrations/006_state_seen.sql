-- SPDX-License-Identifier: AGPL-3.0-only
-- Up to which place in the order of its events this server has made sure that the state of a
-- community's space lacks nothing that was decided (community/merges.py). NULL: not looked at
-- yet; the first pass begins with what the space says then.
ALTER TABLE usir_community_spaces ADD COLUMN state_seen BIGINT;
