-- SPDX-License-Identifier: AGPL-3.0-only
-- Communities of other servers this server blocks (admin-governance.yaml,
-- blocked_communities). space_id: the community's space. server_name and name: the
-- server it was created on and its name, when this server had them at the block.
-- note: the operator's note. blocked_ts: when it was blocked; the list is newest first.
CREATE TABLE usir_governance_blocked_communities (
    space_id TEXT NOT NULL PRIMARY KEY,
    server_name TEXT,
    name TEXT,
    note TEXT,
    blocked_ts BIGINT NOT NULL
);
CREATE INDEX usir_governance_blocked_communities_ts ON usir_governance_blocked_communities (blocked_ts);
