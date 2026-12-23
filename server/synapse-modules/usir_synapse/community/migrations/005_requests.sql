-- SPDX-License-Identifier: AGPL-3.0-only
-- Which community came of which request. An app that got no answer sends its request again
-- with the same number, and is told of the community that it has already. Rows older than a
-- day go when the next community is created.
CREATE TABLE usir_community_requests (
    user_id TEXT NOT NULL,
    request_id TEXT NOT NULL,
    space_id TEXT NOT NULL,
    created_ts BIGINT NOT NULL,
    PRIMARY KEY (user_id, request_id)
);
