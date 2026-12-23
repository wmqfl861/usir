-- SPDX-License-Identifier: AGPL-3.0-only
-- Communities of this server that an operator closes (admin-governance.yaml,
-- closing_communities). state: what is to become of the community. closing: it is frozen,
-- and dissolved at dissolves_ts unless an operator takes it back first; reopening: an
-- operator did, and it is given back; dissolving: its time has come. A row goes once that
-- is done, or once the community is over, whoever ended it. name: the community's when it
-- was closed, if it had one; note: the operator's.
CREATE TABLE usir_governance_closures (
    space_id TEXT NOT NULL PRIMARY KEY,
    state TEXT NOT NULL,
    name TEXT,
    note TEXT,
    closed_ts BIGINT NOT NULL,
    dissolves_ts BIGINT NOT NULL
);
CREATE INDEX usir_governance_closures_ts ON usir_governance_closures (dissolves_ts);
