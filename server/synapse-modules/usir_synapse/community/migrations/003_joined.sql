-- SPDX-License-Identifier: AGPL-3.0-only
-- Which communities this server's accounts are in, one row per account and space, of
-- this server's communities and of other servers': community.max_joined counts them.
-- Kept from the member events of the spaces (usir_synapse.community.joins); a full
-- reconciler pass corrects the rows of its community, and the rows of an account at
-- its limit are checked against the rooms before it is refused.
CREATE TABLE usir_community_joined (
    user_id TEXT NOT NULL,
    space_id TEXT NOT NULL,
    PRIMARY KEY (user_id, space_id)
);
CREATE INDEX usir_community_joined_space ON usir_community_joined (space_id);
