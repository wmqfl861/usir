-- SPDX-License-Identifier: AGPL-3.0-only
--
-- The directory keeps only public data: community cards as their servers
-- publish them, and its own bookkeeping. No user account, no address.

-- One row per submitted community.
--   pending          submitted, waiting for the first successful pull
--   listed           in the index
--   review           held back by the keyword filter, waiting for an operator
--   delisted         the server says it is not listed (404), or served an invalid listing
--   unreachable      delisted after its server stayed unreachable too long; still checked
--   removed          delisted by an operator; submissions are refused until restored
--   rejected_server  its server is on the list of refused servers
CREATE TABLE entries (
    server_name text NOT NULL,
    space_id text NOT NULL,
    status text NOT NULL,
    card jsonb,
    tokens text[] NOT NULL DEFAULT '{}',
    name_tokens text[] NOT NULL DEFAULT '{}',
    member_count bigint NOT NULL DEFAULT 0,
    updated_ts bigint NOT NULL DEFAULT 0,
    content_hash text,
    approved_hash text,
    review_reason text,
    last_error text,
    admin_note text,
    submitted_ts bigint NOT NULL,
    status_ts bigint NOT NULL,
    last_ok_ts bigint,
    next_fetch_ts bigint,
    attempts integer NOT NULL DEFAULT 0,
    unreachable_since_ts bigint,
    PRIMARY KEY (server_name, space_id),
    CONSTRAINT entries_status CHECK (status IN (
        'pending', 'listed', 'review', 'delisted', 'unreachable', 'removed', 'rejected_server'
    ))
);

CREATE INDEX entries_search ON entries USING gin (tokens) WHERE status = 'listed';
CREATE INDEX entries_rank ON entries (member_count DESC, updated_ts DESC, server_name, space_id)
    WHERE status = 'listed';
CREATE INDEX entries_due ON entries (next_fetch_ts) WHERE next_fetch_ts IS NOT NULL;
CREATE INDEX entries_status_ts ON entries (status, status_ts DESC);

-- Servers whose communities are refused.
CREATE TABLE rejected_servers (
    server_name text PRIMARY KEY,
    added_ts bigint NOT NULL
);

-- Filter keywords; listings that contain one go to manual review.
CREATE TABLE keywords (
    keyword text PRIMARY KEY,
    added_ts bigint NOT NULL
);

-- The interest category list, one row.
CREATE TABLE categories (
    singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    version integer NOT NULL,
    body jsonb NOT NULL
);
