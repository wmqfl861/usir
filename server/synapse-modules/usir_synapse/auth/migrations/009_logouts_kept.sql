-- SPDX-License-Identifier: AGPL-3.0-only
-- What was ended is kept for a day, for a device that Synapse creates long after the login
-- check let it through: the devices of logouts.py and the rotations of rotation.py. swept
-- is 1 once the sweeps are done with a row.
ALTER TABLE usir_auth_logouts ADD COLUMN swept INTEGER NOT NULL DEFAULT 0;
ALTER TABLE usir_auth_rotations ADD COLUMN swept INTEGER NOT NULL DEFAULT 0;
