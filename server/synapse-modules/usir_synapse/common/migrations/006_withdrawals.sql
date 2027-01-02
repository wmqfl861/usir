-- SPDX-License-Identifier: AGPL-3.0-only
-- The leaves with which users of this server declined an invitation or took back an application
-- while the other server was away, so that it does not know yet (usir_synapse.common.withdrawals).
-- server: whom to tell.
CREATE TABLE usir_common_withdrawals (
    event_id TEXT NOT NULL PRIMARY KEY,
    server TEXT NOT NULL,
    since_ts BIGINT NOT NULL
);
