-- SPDX-License-Identifier: AGPL-3.0-only
-- The governance log: who did what through /_usir/admin/v1, kept for the operator.
-- action_id: made by the module. actor: from the admin session (admin-auth.yaml).
-- action: what was done, like server.block. target: what it was done to, like the
-- entry of the block list. note: the operator's note, never shown to those concerned.
CREATE TABLE usir_governance_actions (
    action_id TEXT NOT NULL PRIMARY KEY,
    ts BIGINT NOT NULL,
    actor TEXT NOT NULL,
    action TEXT NOT NULL,
    target TEXT NOT NULL,
    note TEXT
);
CREATE INDEX usir_governance_actions_ts ON usir_governance_actions (ts);
