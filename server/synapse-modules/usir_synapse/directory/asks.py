# SPDX-License-Identifier: AGPL-3.0-only
"""How this server shows the directory that a submission is its own (C6).

Anyone may submit a community (``POST /v1/submit``): the directory only uses what it pulls
from the community's server. But what its operators tell the owner of a community that they
removed is for the owner alone. So a submission carries a secret, ``ask``, and the listing,
which the directory pulls from this server, has the hash of it, ``ask_sha256``: when they
fit, the words come with the refusal.

Every community has a secret of its own at every directory, made from one that this server
drew once and keeps in ``usir_directory_meta``. So what one directory got to see opens
nothing at another, and what goes over the wire for one community nothing about the next.
"""

from __future__ import annotations

import hashlib
import hmac
import secrets
from typing import Any

from synapse.module_api import ModuleApi

from usir_synapse.common.signing import b64url

#: Where the secret is kept, in ``usir_directory_meta``.
META = "ask"
CONTEXT = b"usir:directory-ask:v1"


class Asks:
    """``directory`` is the base URL that the operator configured."""

    def __init__(self, api: ModuleApi, directory: str) -> None:
        self._api = api
        self._directory = directory
        self._key: bytes | None = None

    async def of(self, space_id: str) -> str:
        """``ask`` for one community."""
        if self._key is None:
            drawn = secrets.token_bytes(32)
            kept = await self._api.run_db_interaction("usir_directory_ask", _key_txn, drawn.hex())
            self._key = bytes.fromhex(kept)
        message = b"\n".join((CONTEXT, self._directory.encode(), space_id.encode()))
        return b64url(hmac.digest(self._key, message, "sha256"))

    async def hash_of(self, space_id: str) -> str:
        """``ask_sha256`` for one community."""
        return b64url(hashlib.sha256((await self.of(space_id)).encode()).digest())


def _key_txn(txn: Any, drawn: str) -> str:
    """The stored secret; the first process that needs one stores what it drew."""
    txn.execute(
        "INSERT INTO usir_directory_meta (name, value) VALUES (?, ?) ON CONFLICT (name) DO NOTHING",
        (META, drawn),
    )
    txn.execute("SELECT value FROM usir_directory_meta WHERE name = ?", (META,))
    row = txn.fetchone()
    if row is None:  # pragma: no cover - written just above or before
        raise RuntimeError("the secret for the directory lost its row")
    return str(row[0])
