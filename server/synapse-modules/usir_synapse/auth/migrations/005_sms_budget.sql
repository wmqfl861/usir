-- SPDX-License-Identifier: AGPL-3.0-only
-- SMS handed to the provider per UTC day (days since 1970-01-01), for the daily budget
-- (sms.py). A count only: no number, no address. Rows older than 30 days are swept.
CREATE TABLE usir_auth_sms_sent (
    day BIGINT NOT NULL PRIMARY KEY,
    sent BIGINT NOT NULL
);
