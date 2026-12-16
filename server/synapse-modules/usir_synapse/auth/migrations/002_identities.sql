-- SPDX-License-Identifier: AGPL-3.0-only
-- Email addresses, phone numbers and third-party IDs as keyed hashes, and code sessions.

-- Which account an identity belongs to. digest is HMAC-SHA256(identity key, label, kind,
-- value) in hex: the value itself is stored nowhere.
CREATE TABLE usir_auth_identities (
    kind TEXT NOT NULL,
    digest TEXT NOT NULL,
    user_id TEXT NOT NULL,
    created_ts BIGINT NOT NULL,
    PRIMARY KEY (kind, digest)
);
CREATE INDEX usir_auth_identities_user ON usir_auth_identities (user_id);

-- Settings the module keeps for itself, e.g. the fingerprint of the identity key.
CREATE TABLE usir_auth_meta (
    name TEXT NOT NULL PRIMARY KEY,
    value TEXT NOT NULL
);

-- An email or SMS code on its way: the hashes of the session ID, the destination and
-- the code, never the code or the destination.
CREATE TABLE usir_auth_code_sessions (
    session_hash TEXT NOT NULL PRIMARY KEY,
    kind TEXT NOT NULL,
    digest TEXT NOT NULL,
    code_hash TEXT NOT NULL,
    attempts_left INTEGER NOT NULL,
    invite_code TEXT,
    expires_ts BIGINT NOT NULL
);
CREATE INDEX usir_auth_code_sessions_expiry ON usir_auth_code_sessions (expires_ts);
