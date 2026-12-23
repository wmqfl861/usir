-- SPDX-License-Identifier: AGPL-3.0-only
--
-- The community directory's database, made on the first start of its PostgreSQL.
-- The directory makes its tables itself, as a user that owns nothing else.
CREATE ROLE directory LOGIN;
CREATE DATABASE directory OWNER directory;
