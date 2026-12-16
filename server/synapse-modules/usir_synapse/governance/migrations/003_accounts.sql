-- SPDX-License-Identifier: AGPL-3.0-only
-- Accounts of this server under a sanction (admin-governance.yaml, accounts): what
-- Synapse does not keep. state: suspended, or deactivated (final). since_ts: when the
-- account entered that state, for the list. suspended_ts and appeal_until_ts: when the
-- suspension began and when its appeal period ends. deactivated_ts: when it was
-- deactivated. note: the operator's note of the last suspension or deactivation, never
-- shown to the account. A row goes when the suspension is lifted.
CREATE TABLE usir_governance_accounts (
    user_id TEXT NOT NULL PRIMARY KEY,
    state TEXT NOT NULL,
    since_ts BIGINT NOT NULL,
    suspended_ts BIGINT NOT NULL,
    appeal_until_ts BIGINT NOT NULL,
    deactivated_ts BIGINT,
    note TEXT
);
CREATE INDEX usir_governance_accounts_state ON usir_governance_accounts (state, since_ts);
