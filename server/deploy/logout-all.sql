-- SPDX-License-Identifier: AGPL-3.0-only
--
-- Ends every session on this server: bin/logout-all runs this while Synapse is
-- stopped (it keeps tokens in memory), install.sh --restore --logout-all before
-- Synapse starts on the restored database.
--
-- The access tokens expire, they do not go: Synapse answers an expired one with
-- soft_logout, which tells the app that nobody removed its device, and that it
-- only has to log in again. The devices, their keys and what waits for them stay
-- as they are until the login on the new device completes its takeover. A
-- refresh token (the clients of U社 ask for none) must not get a new one.
UPDATE access_tokens SET valid_until_ms = 0;
UPDATE refresh_tokens SET expiry_ts = 0, ultimate_session_expiry_ts = 0;
-- Logins that had not finished, and the sessions of the back office.
DELETE FROM login_tokens;
DELETE FROM usir_auth_login_grants;
DELETE FROM usir_auth_admin_sessions;
