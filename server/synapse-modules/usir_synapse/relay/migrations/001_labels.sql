-- SPDX-License-Identifier: AGPL-3.0-only
-- The relay user name's label of each account and UTC day; only the module knows whose
-- a label is (usir_synapse.relay.service). Kept for a few days, for traffic counts.
CREATE TABLE usir_relay_labels (
    day INTEGER NOT NULL,
    user_id TEXT NOT NULL,
    label TEXT NOT NULL,
    PRIMARY KEY (day, user_id)
);
CREATE UNIQUE INDEX usir_relay_labels_label ON usir_relay_labels (label);
