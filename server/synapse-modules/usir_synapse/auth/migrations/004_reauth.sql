-- SPDX-License-Identifier: AGPL-3.0-only
-- Second verification (reauth.py) and deactivation (deactivate.py).

-- Second verifications in progress. reauth_hash is the SHA-256 of the reauth ID; for an
-- email the code is in usir_auth_code_sessions under the same ID, with its own kind.
-- user_id is the account named at the start (NULL: found by the address at verify);
-- uia_hash the SHA-256 of the Matrix UIA session for purpose matrix_uia.
CREATE TABLE usir_auth_reauth (
    reauth_hash TEXT NOT NULL PRIMARY KEY,
    method TEXT NOT NULL,
    purpose TEXT NOT NULL,
    user_id TEXT,
    uia_hash TEXT,
    expires_ts BIGINT NOT NULL
);
CREATE INDEX usir_auth_reauth_expiry ON usir_auth_reauth (expires_ts);
CREATE INDEX usir_auth_reauth_user ON usir_auth_reauth (user_id);

-- Credentials of a finished second verification, by the SHA-256 of their value: one
-- account, one purpose, for matrix_uia one UIA session, used once.
CREATE TABLE usir_auth_reauth_credentials (
    credential_hash TEXT NOT NULL PRIMARY KEY,
    user_id TEXT NOT NULL,
    purpose TEXT NOT NULL,
    uia_hash TEXT,
    expires_ts BIGINT NOT NULL
);
CREATE INDEX usir_auth_reauth_credentials_expiry ON usir_auth_reauth_credentials (expires_ts);
CREATE INDEX usir_auth_reauth_credentials_user ON usir_auth_reauth_credentials (user_id);

-- Deactivations the owner asked for, from just before Synapse is called until the
-- module has dropped what it kept of the account. A row left by a crash is finished by
-- the sweep once Synapse shows the account deactivated.
CREATE TABLE usir_auth_deactivations (
    user_id TEXT NOT NULL PRIMARY KEY,
    requested_ts BIGINT NOT NULL
);
