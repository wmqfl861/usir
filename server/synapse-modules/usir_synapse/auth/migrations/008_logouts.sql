-- SPDX-License-Identifier: AGPL-3.0-only
-- Devices whose time is over: they are logged out, and again for a minute (logouts.py),
-- because the login check may have let one through that Synapse has not created yet.
-- ended_ts is when that was; the sweep drops the row a minute later. device_id '' stands
-- for every device of the account (a deactivated account).
CREATE TABLE usir_auth_logouts (
    user_id TEXT NOT NULL,
    device_id TEXT NOT NULL,
    ended_ts BIGINT NOT NULL
);
CREATE UNIQUE INDEX usir_auth_logouts_device ON usir_auth_logouts (user_id, device_id);
CREATE INDEX usir_auth_logouts_ts ON usir_auth_logouts (ended_ts);
