-- SPDX-License-Identifier: AGPL-3.0-only
-- The leaves with which users of this server declined an invitation or took back an application
-- while the other server was away, so that it does not know yet (usir_synapse.common.withdrawals).
-- servers: whom to tell, with spaces between them; one is enough.
CREATE TABLE usir_common_withdrawals (
    event_id TEXT NOT NULL PRIMARY KEY,
    servers TEXT NOT NULL,
    since_ts BIGINT NOT NULL
);
