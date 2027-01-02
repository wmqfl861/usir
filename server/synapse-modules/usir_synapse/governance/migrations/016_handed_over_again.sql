-- SPDX-License-Identifier: AGPL-3.0-only
-- A report is announced for 7 days, and once more after its recipient fetched the details,
-- as it may not have got them, or not kept them (handover.py). So next_try_ts can be set
-- beside picked_up_ts, and token_hash again; a token ends 1 hour after the announcement
-- that brought it. pickups: how often the recipient fetched the details. refused_ts: when
-- it said that it does not take the report, or this server found that it no longer deals
-- with the recipient. Whatever was given up after an hour before this script is announced
-- again, as far as it is not too old; who had refused it says so again.
ALTER TABLE usir_governance_handovers ADD COLUMN pickups INTEGER NOT NULL DEFAULT 0;
ALTER TABLE usir_governance_handovers ADD COLUMN refused_ts BIGINT;
UPDATE usir_governance_handovers SET next_try_ts = expires_ts
    WHERE picked_up_ts IS NULL AND next_try_ts IS NULL;
