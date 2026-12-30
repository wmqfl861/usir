-- SPDX-License-Identifier: AGPL-3.0-only
-- removal: with the refusal ``removed``, since when an operator of the directory keeps the
-- community out and what they tell its owner about why, as JSON (``Removal`` in
-- directory.yaml); NULL when the directory did not say.
ALTER TABLE usir_directory_submissions ADD COLUMN removal TEXT;
-- What this package remembers for itself, by name. ask: the secret, in hexadecimal digits,
-- from which the ones are made that show the directory who submits (asks.py).
CREATE TABLE usir_directory_meta (
    name TEXT NOT NULL PRIMARY KEY,
    value TEXT NOT NULL
);
