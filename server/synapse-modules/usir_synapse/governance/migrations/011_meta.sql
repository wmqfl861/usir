-- SPDX-License-Identifier: AGPL-3.0-only
-- What governance remembers of its own work, by name, as JSON. letters: when the last letter
-- about new reports went to the operator, and how far it went (letters.py).
CREATE TABLE usir_governance_meta (
    name TEXT NOT NULL PRIMARY KEY,
    value TEXT NOT NULL
);
