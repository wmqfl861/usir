-- SPDX-License-Identifier: AGPL-3.0-only
--
-- The refused servers are entries, as on a server's own block list
-- (BlockedServerEntry in contracts/http/admin-governance.yaml): a host, which
-- refuses that server on every port, or `*.` and a domain, which refuses every
-- name below it. A server refused with its port so far is refused on all of them.
ALTER TABLE rejected_servers RENAME COLUMN server_name TO entry;

INSERT INTO rejected_servers (entry, added_ts)
    SELECT regexp_replace(entry, ':[0-9]+$', ''), min(added_ts)
    FROM rejected_servers WHERE entry ~ ':[0-9]+$' GROUP BY 1
    ON CONFLICT DO NOTHING;
DELETE FROM rejected_servers WHERE entry ~ ':[0-9]+$';

UPDATE entries
    SET status = 'rejected_server', status_ts = (extract(epoch FROM now()) * 1000)::bigint,
        next_fetch_ts = NULL, tokens = '{}', name_tokens = '{}'
    WHERE status NOT IN ('rejected_server', 'removed')
        AND regexp_replace(server_name, ':[0-9]+$', '') IN (SELECT entry FROM rejected_servers);

-- How long the details of a report are as JSON, so that a page of the queue can stop
-- before it gets too large.
ALTER TABLE reports ADD COLUMN report_bytes bigint NOT NULL DEFAULT 0;
UPDATE reports SET report_bytes = octet_length(report::text);
ALTER TABLE reports ALTER COLUMN report_bytes DROP DEFAULT;
