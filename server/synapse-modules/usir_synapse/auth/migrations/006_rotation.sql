-- SPDX-License-Identifier: AGPL-3.0-only
-- Key rotation (rotation.py).

-- The key position each device of a key identity logged in with (logins.py records it
-- when the grant is used; a rotation moves the device that asked for it to the new
-- position). After a rotation every device below the current position is logged out.
CREATE TABLE usir_auth_key_devices (
    user_id TEXT NOT NULL,
    device_id TEXT NOT NULL,
    position INTEGER NOT NULL
);
CREATE UNIQUE INDEX usir_auth_key_devices_device ON usir_auth_key_devices (user_id, device_id);

-- Rotations whose logouts are not done: one row per account, with the device that asked
-- (NULL for a token without one). The request logs the other devices out at once, the
-- sweep once more a minute later (a Matrix login that used its grant before the rotation
-- may create its device after the first round) and then drops the row.
CREATE TABLE usir_auth_rotations (
    user_id TEXT NOT NULL PRIMARY KEY,
    device_id TEXT,
    rotated_ts BIGINT NOT NULL
);
CREATE INDEX usir_auth_rotations_ts ON usir_auth_rotations (rotated_ts);
