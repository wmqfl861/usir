-- SPDX-License-Identifier: AGPL-3.0-only
-- Login passphrases of accounts that log in with an email address or a phone number
-- (login_guard.py): one row per account that has set one.

-- passphrase_hash is the Argon2id string of libsodium, parameters and salt included, over
-- an HMAC-SHA256 of the passphrase with the identity key; the passphrase is stored
-- nowhere. wrong_attempts counts the wrong ones in a row, last_wrong_ts is when the last
-- of them came (NULL: none), and no passphrase is looked at before retry_ts (0: no wait).
CREATE TABLE usir_auth_login_guards (
    user_id TEXT NOT NULL PRIMARY KEY,
    passphrase_hash TEXT NOT NULL,
    set_ts BIGINT NOT NULL,
    wrong_attempts INTEGER NOT NULL,
    last_wrong_ts BIGINT,
    retry_ts BIGINT NOT NULL
);
