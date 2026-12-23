# SPDX-License-Identifier: AGPL-3.0-only
"""Looking at, quarantining and deleting files through the admin API
(admin-governance.yaml, ``viewMedia``, ``quarantineMedia``, ``unquarantineMedia`` and
``deleteMedia``; AC12, R10-05).

The files are Synapse's: the module looks them up, quarantines, releases and deletes
them through Synapse's admin API (``ctx.admin``), and reads them from its media
repository (``files``), never through its tables.

- Looking: the bytes as this server keeps them, also of a quarantined file, for the
  operator who has to judge a report or a file. An encrypted file stays encrypted; its
  key is in the message it was sent with, which only a report shows the operator. A file
  of another server that is not kept here is fetched from there only when the operator
  asks for that: the other server notices, and it chooses what it hands out.
- Quarantine: this server no longer serves the file, one uploaded here or its copy of
  another server's; Synapse answers 404 for it from then on. A file this server does
  not hold answers 404, so a file can only be quarantined once someone here has
  fetched it. Quarantining a quarantined file changes nothing.
- Lifting the quarantine serves the file again; for a file that is not quarantined it
  changes nothing.
- Deleting is only for this server's files (``USIR_GOVERNANCE_NOT_LOCAL`` for another
  server's: quarantine the copy instead) and cannot be undone. ``hooks.media_deleted``
  then tells WP2's media package, which releases its claim and gives the quota back.

Every change, and every look, goes to the governance log, with the file's ``mxc://`` URI
as the target.
"""

from __future__ import annotations

import re
from typing import TYPE_CHECKING, Any, Protocol

from synapse.module_api.errors import Codes, SynapseError

from usir_synapse.common.error_codes import (
    USIR_GOVERNANCE_MEDIA_NOT_HELD,
    USIR_GOVERNANCE_NOT_LOCAL,
)
from usir_synapse.common.errors import UsirError
from usir_synapse.common.router import Access, Call, Group
from usir_synapse.governance.admin import OWNER, actor, check_version, invalid, note_of
from usir_synapse.governance.files import send

if TYPE_CHECKING:
    from usir_synapse.common.hooks import Hooks
    from usir_synapse.common.router import Router
    from usir_synapse.common.service import MediaInfo
    from usir_synapse.governance.actions import ActionLog
    from usir_synapse.governance.files import Files

#: ``MediaServerName`` and ``MediaId`` of the contract. Unlike server names elsewhere
#: (``servers.valid_server_name``) this one may have capitals: a message can point to
#: ``mxc://Evil.Example/…`` whoever its sender is, Synapse keeps the file under the name
#: as written there, and the operator must be able to quarantine it.
MEDIA_SERVER_NAME_RE = re.compile(r"([A-Za-z0-9.-]+|\[[0-9A-Fa-f:.]+\])(:[0-9]{1,5})?")
MEDIA_ID_RE = re.compile(r"[A-Za-z0-9_-]{1,255}")


class MediaAdminApi(Protocol):
    async def media_info(self, server_name: str, media_id: str) -> MediaInfo | None: ...

    async def quarantine_media(self, server_name: str, media_id: str) -> None: ...

    async def unquarantine_media(self, server_name: str, media_id: str) -> None: ...

    async def delete_media(self, server_name: str, media_id: str) -> None: ...


def mxc(server_name: str, media_id: str) -> str:
    return f"mxc://{server_name}/{media_id}"


def fetch_of(call: Call) -> bool:
    """The body of ``viewMedia``: ``{"v": 1, "fetch": true}``, ``fetch`` optional."""
    body = call.json()
    check_version(body)
    fetch = body.get("fetch", False)
    if not isinstance(fetch, bool):
        raise invalid("fetch")
    return fetch


class MediaAdmin:
    def __init__(
        self,
        admin: MediaAdminApi,
        files: Files,
        hooks: Hooks,
        log: ActionLog,
        server_name: str,
    ) -> None:
        self._admin = admin
        self._files = files
        self._hooks = hooks
        self._log = log
        self._server_name = server_name

    def register(self, router: Router) -> None:
        file = "/media/{server_name}/{media_id}"
        for method, path, handler in (
            ("POST", f"{file}/view", self.view),
            ("POST", f"{file}/quarantine", self.quarantine),
            ("DELETE", f"{file}/quarantine", self.unquarantine),
            ("DELETE", file, self.delete),
        ):
            router.add(Group.ADMIN, method, path, handler, access=Access.ADMIN, owner=OWNER)

    def _target(self, call: Call) -> tuple[str, str]:
        server_name = call.params["server_name"]
        media_id = call.params["media_id"]
        if len(server_name) > 255 or MEDIA_SERVER_NAME_RE.fullmatch(server_name) is None:
            raise invalid("server_name")
        if MEDIA_ID_RE.fullmatch(media_id) is None:
            raise invalid("media_id")
        return server_name, media_id

    async def _held(self, server_name: str, media_id: str) -> MediaInfo:
        info = await self._admin.media_info(server_name, media_id)
        if info is None:
            raise SynapseError(404, "this server holds no such file", Codes.NOT_FOUND)
        return info

    async def view(self, call: Call) -> None:
        """Answers with the file itself, once the look is in the log."""
        who = actor(call)
        server_name, media_id = self._target(call)
        fetch = fetch_of(call)
        file = await self._files.open(server_name, media_id)
        if file is None and server_name != self._server_name:
            if not fetch:
                raise UsirError(USIR_GOVERNANCE_MEDIA_NOT_HELD)
            await self._files.fetch(server_name, media_id)
            file = await self._files.open(server_name, media_id)
        if file is None:
            raise SynapseError(404, "there is no such file", Codes.NOT_FOUND)
        with file.responder:
            await self._log.record(who, "media.view", mxc(server_name, media_id), None)
            await send(call.request, file)

    async def quarantine(self, call: Call) -> tuple[int, dict[str, Any]]:
        who = actor(call)
        server_name, media_id = self._target(call)
        note = note_of(call)
        info = await self._held(server_name, media_id)
        if not info.quarantined:
            await self._admin.quarantine_media(server_name, media_id)
            await self._log.record(who, "media.quarantine", mxc(server_name, media_id), note)
        return 200, {"v": 1}

    async def unquarantine(self, call: Call) -> tuple[int, dict[str, Any]]:
        who = actor(call)
        server_name, media_id = self._target(call)
        info = await self._held(server_name, media_id)
        if info.quarantined:
            await self._admin.unquarantine_media(server_name, media_id)
            await self._log.record(who, "media.unquarantine", mxc(server_name, media_id), None)
        return 200, {"v": 1}

    async def delete(self, call: Call) -> tuple[int, dict[str, Any]]:
        who = actor(call)
        server_name, media_id = self._target(call)
        if server_name != self._server_name:
            raise UsirError(USIR_GOVERNANCE_NOT_LOCAL)
        await self._held(server_name, media_id)
        await self._admin.delete_media(server_name, media_id)
        await self._log.record(who, "media.delete", mxc(server_name, media_id), None)
        await self._hooks.media_deleted(server_name, media_id)
        return 200, {"v": 1}
