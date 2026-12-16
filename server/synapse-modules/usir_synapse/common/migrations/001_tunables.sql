-- SPDX-License-Identifier: AGPL-3.0-only
-- Tunable values changed through the admin API (usir_synapse.common.tunables).
-- value is the JSON encoding of the value; defaults are not stored.
CREATE TABLE usir_common_tunables (
    name TEXT NOT NULL PRIMARY KEY,
    value TEXT NOT NULL,
    updated_ts BIGINT NOT NULL
);
