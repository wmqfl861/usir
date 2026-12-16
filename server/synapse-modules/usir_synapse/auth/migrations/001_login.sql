-- SPDX-License-Identifier: AGPL-3.0-only
-- Login grants, takeovers, key identities, single-use nonces and invite codes
-- (usir_synapse.auth). No table holds an address, an email address or a phone number.

-- One row per login the module allowed and the app has not completed yet
-- (logins.py). device_id NULL: any device, development logins only.
CREATE TABLE usir_auth_login_grants (
    grant_id TEXT NOT NULL PRIMARY KEY,
    user_id TEXT NOT NULL,
    device_id TEXT,
    kind TEXT NOT NULL,
    expires_ts BIGINT NOT NULL
);
CREATE INDEX usir_auth_login_grants_user ON usir_auth_login_grants (user_id);
CREATE INDEX usir_auth_login_grants_expiry ON usir_auth_login_grants (expires_ts);

-- At most one pending takeover per account (takeover.py).
CREATE TABLE usir_auth_takeovers (
    user_id TEXT NOT NULL PRIMARY KEY,
    new_device_id TEXT NOT NULL,
    started_ts BIGINT NOT NULL,
    deadline_ts BIGINT NOT NULL
);
CREATE INDEX usir_auth_takeovers_deadline ON usir_auth_takeovers (deadline_ts);

-- Every key a key identity has had (keys.py): the root at position 0, each rotation
-- one position up, with the statement that introduced the key. The highest position
-- is the current key.
CREATE TABLE usir_auth_keys (
    public_key TEXT NOT NULL PRIMARY KEY,
    user_id TEXT NOT NULL,
    position INTEGER NOT NULL,
    statement TEXT,
    created_ts BIGINT NOT NULL
);
CREATE UNIQUE INDEX usir_auth_keys_position ON usir_auth_keys (user_id, position);

-- SHA-256 of the key-login challenges and OIDC server nonces handed out (nonces.py).
CREATE TABLE usir_auth_nonces (
    nonce_hash TEXT NOT NULL PRIMARY KEY,
    purpose TEXT NOT NULL,
    expires_ts BIGINT NOT NULL
);
CREATE INDEX usir_auth_nonces_expiry ON usir_auth_nonces (expires_ts);

-- Invite codes (invites.py). max_uses and expires_ts NULL: no limit.
CREATE TABLE usir_auth_invite_codes (
    code TEXT NOT NULL PRIMARY KEY,
    uses INTEGER NOT NULL,
    max_uses INTEGER,
    expires_ts BIGINT,
    created_ts BIGINT NOT NULL,
    revoked_ts BIGINT
);
