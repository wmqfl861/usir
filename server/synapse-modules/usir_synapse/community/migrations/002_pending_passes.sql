-- SPDX-License-Identifier: AGPL-3.0-only
-- Since when the reconciler has had work for a community that it has not finished:
-- set when a change arrives, cleared after a pass that left nothing to do. After a
-- restart the start-up passes take these communities first, the longest waiting
-- first, instead of finding them somewhere in the sweep over every community.
ALTER TABLE usir_community_spaces ADD COLUMN pending_since BIGINT;
