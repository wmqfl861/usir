-- SPDX-License-Identifier: AGPL-3.0-only
--
-- What the owner of a community that an operator removed is told about why (Told in
-- contracts/http/admin-governance.yaml), and when their server first asked for what it
-- says now.
ALTER TABLE entries ADD COLUMN told jsonb;
ALTER TABLE entries ADD COLUMN heard_ts bigint;
