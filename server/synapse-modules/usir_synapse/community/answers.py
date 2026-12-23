# SPDX-License-Identifier: AGPL-3.0-only
"""What this part asks other servers for is small: what a community shows in public, a signed
invitation, a version. Synapse's federation client takes up to 100 MiB of whatever they send
instead and parses it in one go, so that any of them could fill this server's memory."""

from __future__ import annotations

# Not part of the stable module API: pinned together with Synapse (requirements-dev.txt).
from synapse.http.matrixfederationclient import JsonParser


class SmallObject(JsonParser):
    """For ``get_json`` and ``put_json``, a new one for each answer. The connection is cut
    where an answer gets longer, which then counts as none (``RequestSendFailed``)."""

    #: Any event fits, whose 64 KiB can take this much when every other character is escaped.
    MAX_RESPONSE_SIZE = 256 * 1024
