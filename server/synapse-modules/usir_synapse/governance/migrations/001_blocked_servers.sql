-- SPDX-License-Identifier: AGPL-3.0-only
-- Servers this server does not deal with (admin-governance.yaml, blocked_servers).
-- entry: a server name without port or "*." and a domain, lower case (BlockedServerEntry).
-- note: the operator's note, blocked_ts: when it was added.
CREATE TABLE usir_governance_blocked_servers (entry TEXT NOT NULL PRIMARY KEY, note TEXT, blocked_ts BIGINT NOT NULL);
