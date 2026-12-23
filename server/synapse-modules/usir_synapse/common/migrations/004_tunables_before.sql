-- SPDX-License-Identifier: AGPL-3.0-only
-- A lower value of a tunable that says how long something is kept takes effect days after the
-- change (usir_synapse.common.tunables). Until before_until_ts what counts is before_value,
-- the JSON encoding of the value in effect when it was changed. Both are NULL otherwise.
ALTER TABLE usir_common_tunables ADD COLUMN before_value TEXT;
ALTER TABLE usir_common_tunables ADD COLUMN before_until_ts BIGINT;
