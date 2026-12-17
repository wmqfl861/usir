-- SPDX-License-Identifier: AGPL-3.0-only
-- Each account's relayed traffic per UTC day (usir_synapse.relay.traffic): the bytes
-- between the phone and the relay in both directions, as coturn reports them. Kept
-- for a few days, like the labels.
CREATE TABLE usir_relay_usage (
    user_id TEXT NOT NULL,
    day INTEGER NOT NULL,
    bytes BIGINT NOT NULL,
    PRIMARY KEY (user_id, day)
);
-- The last UTC day coturn reported traffic under a label: a session can relay long
-- after the day of its credential, and its label is kept while it does.
ALTER TABLE usir_relay_labels ADD COLUMN last_day INTEGER;
