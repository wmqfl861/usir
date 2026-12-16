-- SPDX-License-Identifier: AGPL-3.0-only
-- Sessions of the admin back end (admin.py): the SHA-256 of the cookie value, who acts,
-- and when the session ends. Login links are not stored: the single-use mark of a
-- used link goes into usir_auth_nonces.
CREATE TABLE usir_auth_admin_sessions (
    session_hash TEXT NOT NULL PRIMARY KEY,
    actor TEXT NOT NULL,
    created_ts BIGINT NOT NULL,
    expires_ts BIGINT NOT NULL
);
CREATE INDEX usir_auth_admin_sessions_expiry ON usir_auth_admin_sessions (expires_ts);
