# SPDX-License-Identifier: AGPL-3.0-only
"""What this server keeps about an account, for whoever it belongs to (R10-09).

Everybody may ask for a copy, and the privacy page says so. The app fetches it, all of it, and
writes it to a file: nobody has to write a letter, prove who they are and wait, and no operator
gets to see it. Whoever can ask is logged in as the account, and finds little here that the
account could not fetch one by one.

A page holds sections of ``OwnData`` (client-governance.yaml), and a section that goes on in the
next one is a list. What the other sub-packages keep they answer themselves (``hooks.own_data``).
The rest is Synapse's, read from its tables: each of them that names an account is in
tests/governance/test_synapse_own_data.py, with where it is found here or why not. Left out are

- what this server cannot read either: messages of private chats, keys and whatever else the
  app encrypted. Only that it is there is said. So is the backup of the message keys, without
  which nobody can guess a recovery passphrase from a file that got lost;
- what keeps others out: tokens, and the address by which a phone is woken;
- what is about others: who reported the account, and what operators noted about it. What an
  operator wrote *to* the account is in it;
- what follows from the rest and is there for speed, such as who shares a room with whom.

Not part of the module API: pinned together with Synapse (requirements-dev.txt).
"""

from __future__ import annotations

import base64
import binascii
import json
from collections.abc import Awaitable, Callable, Mapping, Sequence
from typing import TYPE_CHECKING, Any, Final

from synapse.api.errors import Codes, SynapseError
from synapse.storage.databases.main.events_worker import EventRedactBehaviour

from usir_synapse.common.ratelimit import Limit
from usir_synapse.common.rooms import RoomKind
from usir_synapse.common.router import Access, Call, Group
from usir_synapse.governance.admin import OWNER, invalid
from usir_synapse.governance.communities import NAME, name_of
from usir_synapse.governance.guard import MEMBER
from usir_synapse.governance.reports import SETTINGS, Limiter, Report, ReportStore

if TYPE_CHECKING:
    from synapse.module_api import ModuleApi

    from usir_synapse.common.hooks import Question
    from usir_synapse.common.rooms import RoomKinds
    from usir_synapse.common.router import Router
    from usir_synapse.governance.messages import DeletedMessages
    from usir_synapse.governance.seen import SeenRooms, State

ROUTE: Final = "/account/data"
#: One copy is a few of these: the first page asks about every room of the account.
FIRST_LIMIT = Limit(per_second=1 / 1800, burst=5)
NEXT_LIMIT = Limit(per_second=1.0, burst=100)
#: Files and messages in one page, and how many bytes the messages of one may have; an event
#: has at most 64 KiB.
PAGE = 200
PAGE_BYTES = 1024 * 1024
#: Events of all senders that one page looks at: there is no index by sender.
LOOK_AT = 50_000
#: More than an account can make while they are kept (governance.reports_per_day).
REPORTS_MAX = 10_000
#: Later than every event and every file.
END: Final = 2**63 - 1
CURSOR_MAX = 512
FILES: Final = "files"
MESSAGES: Final = "messages"
DM_MARKER = "org.usir.dm"
ROLES = "org.usir.community.roles"
#: Of what an account sends into a room, not something it said: what is encrypted, which
#: message it deleted, and what Synapse writes in its name.
NOT_SAID = ("m.room.encrypted", "m.room.redaction", "org.matrix.dummy_event")
#: Where the app keeps the keys that it encrypted with the recovery passphrase or key.
SECRETS = "m.secret_storage."

Cursor = tuple[str, int, str]


class OwnData:
    def __init__(
        self,
        api: ModuleApi,
        rooms: RoomKinds,
        seen: SeenRooms,
        parts: Question,
        standing: Callable[[str], Awaitable[Mapping[str, Any]]],
        reports: ReportStore,
        deleted: DeletedMessages,
        limiter: Limiter,
        clock_ms: Callable[[], int],
    ) -> None:
        self._api = api
        self._rooms = rooms
        self._seen = seen
        self._parts = parts
        self._standing = standing
        self._reports = reports
        self._deleted = deleted
        self._limiter = limiter
        self._clock_ms = clock_ms

    def register(self, router: Router) -> None:
        router.add(Group.CLIENT, "GET", ROUTE, self.get, access=Access.USER, owner=OWNER)

    async def get(self, call: Call) -> tuple[int, dict[str, Any]]:
        """``getOwnData``: also for a suspended account."""
        user_id = call.user_id
        if user_id is None:  # the router checked the token: Access.USER
            raise SynapseError(401, "not logged in", Codes.MISSING_TOKEN)
        cursor = call.query("cursor")
        if cursor is None:
            await self._limiter.check("governance.own_data", user_id, FIRST_LIMIT)
            data, after = await self._about(user_id), (FILES, END, "")
        else:
            at = decode_cursor(cursor)
            await self._limiter.check("governance.own_data.next", user_id, NEXT_LIMIT)
            data, after = await (self._files if at[0] == FILES else self._messages)(user_id, at)
        page = {"v": 1, "data": data}
        if after is not None:
            page["next_cursor"] = encode_cursor(after)
        return 200, page

    async def _about(self, user_id: str) -> dict[str, Any]:
        """All but the files and the messages."""
        run = self._api.run_db_interaction
        data: dict[str, Any] = {"user_id": user_id, "as_of_ts": self._clock_ms()}
        data |= await run("usir_governance_own_account", _account_txn, user_id)
        data |= await self._parts(user_id)
        data |= await self._standing(user_id)
        memberships = await run("usir_governance_own_rooms", _memberships_txn, user_id)
        data["rooms"] = [await self._room(user_id, *row) for row in memberships]
        data["rooms"].sort(key=_private_chats_first)
        reports = await self._reports.page_of(user_id, None, REPORTS_MAX)
        data["reports"] = [_report(report) for report in reports]
        data["deleted_messages"] = [
            {"room_id": one.room_id, "event_id": one.event_id, **one.for_sender()}
            for one in await self._deleted.of_sender(user_id)
        ]
        return data

    async def _room(
        self, user_id: str, room_id: str, membership: str, since_ts: int | None
    ) -> dict[str, Any]:
        """``OwnRoom``: also of one that they left, for as long as this server knows of it."""
        room: dict[str, Any] = {"room_id": room_id, "membership": membership}
        if since_ts is not None:
            room["since_ts"] = since_ts
        # What became of a room after they left, or before they were let in, is not for them.
        look = self._seen.state if membership == "join" else self._seen.last_state
        known = await self._rooms.classify(room_id, remote=True)
        wanted = [(kind, "") for kind in (DM_MARKER, NAME, SETTINGS, ROLES)]
        state = await look(user_id, room_id, wanted)
        if known.kind is RoomKind.DM or (DM_MARKER, "") in state:
            room["kind"] = RoomKind.DM.value
            # One account; whoever let in a third one did not do it with the app.
            members = await look(user_id, room_id, [(MEMBER, None)])
            others = {key for kind, key in members if kind == MEMBER} - {user_id}
            others = others or await self._seen.inviters(user_id, room_id) - {user_id}
            return room | ({"with": sorted(others)} if others else {})
        if known.kind is not RoomKind.NONE:
            room["kind"] = known.kind.value
            if known.space_id is not None and known.space_id != room_id:
                room["space_id"] = known.space_id
        elif membership == "invite":  # from another server: there is no more of it here
            room["invited_by"] = sorted(await self._seen.inviters(user_id, room_id))
        if (name := name_of(state.get((NAME, "")))) is not None:
            room["name"] = name
        if _content(state, SETTINGS).get("owner") == user_id:
            room["role"] = "owner"
        elif user_id in _admins(_content(state, ROLES)):
            room["role"] = "admin"
        return room

    async def _files(self, user_id: str, at: Cursor) -> tuple[dict[str, Any], Cursor | None]:
        """What they uploaded, the newest first; then come the messages."""
        rows = await self._api.run_db_interaction(
            "usir_governance_own_files", _files_txn, user_id, at[1], at[2], PAGE + 1
        )
        files = []
        for media_id, media_type, size, created_ts, name in rows[:PAGE]:
            file = {
                "url": f"mxc://{self._api.server_name}/{media_id}",
                "created_ts": int(created_ts),
                "bytes": size,
                "type": media_type,
                "name": name,
            }
            files.append({key: value for key, value in file.items() if value is not None})
        if len(rows) > PAGE:
            media_id, _, _, created_ts, _ = rows[PAGE - 1]
            return {"files": files}, (FILES, int(created_ts), str(media_id))
        return {"files": files}, (MESSAGES, END, "")

    async def _messages(self, user_id: str, at: Cursor) -> tuple[dict[str, Any], Cursor | None]:
        """What they said where this server can read it: room by room, the newest first. A page
        can have none and still not be the last, where many others have written."""
        run, store = self._api.run_db_interaction, self._api._hs.get_datastores().main
        found: list[dict[str, Any]] = []
        size, left = 0, LOOK_AT
        for room_id in await run("usir_governance_own_room_ids", _room_ids_txn, user_id, at[2]):
            before = at[1] if room_id == at[2] else END
            while True:
                if left <= 0:
                    return {"messages": found}, (MESSAGES, before, room_id)
                looked, oldest, sent = await run(
                    "usir_governance_own_messages", _sent_txn, user_id, room_id, before, left
                )
                left -= looked
                # Synapse knows best which of them are deleted.
                events = await store.get_events(
                    [event_id for event_id, _ in sent], EventRedactBehaviour.block
                )
                for event_id, ordering in sent:
                    before = ordering
                    if (event := events.get(event_id)) is None:
                        continue
                    found.append(_message(event))
                    size += len(json.dumps(found[-1]))
                    if len(found) >= PAGE or size >= PAGE_BYTES:
                        return {"messages": found}, (MESSAGES, before, room_id)
                if len(sent) >= PAGE:
                    continue  # there may be more between the last of them and the oldest
                if oldest is None:
                    break
                before = oldest
        return {"messages": found}, None


def _private_chats_first(room: Mapping[str, Any]) -> tuple[Any, ...]:
    """And each community before its channels."""
    community = room.get("space_id")
    return room.get("kind") != RoomKind.DM.value, community or room["room_id"], community or ""


def _content(state: State, event_type: str) -> Mapping[str, Any]:
    content = getattr(state.get((event_type, "")), "content", None)
    return content if isinstance(content, Mapping) else {}


def _admins(roles: Mapping[str, Any]) -> Sequence[Any]:
    """Another server may have written anything there."""
    admins = roles.get("admins")
    return admins if isinstance(admins, list | tuple) else ()


def _message(event: Any) -> dict[str, Any]:
    return {
        "room_id": event.room_id,
        "event_id": event.event_id,
        "type": event.type,
        "sent_ts": event.origin_server_ts,
        "content": event.get_dict()["content"],
    }


def _report(report: Report) -> dict[str, Any]:
    """What they reported: without what they showed for it, which others wrote."""
    body = report.for_reporter()
    return body if report.comment is None else body | {"comment": report.comment}


def encode_cursor(cursor: Cursor) -> str:
    raw = "|".join(map(str, cursor)).encode()
    return base64.urlsafe_b64encode(raw).decode("ascii").rstrip("=")


def decode_cursor(cursor: str) -> Cursor:
    if len(cursor) > CURSOR_MAX:
        raise invalid("cursor")
    try:
        raw = base64.urlsafe_b64decode(cursor + "=" * (-len(cursor) % 4)).decode()
    except (binascii.Error, ValueError):
        raise invalid("cursor") from None
    section, _, rest = raw.partition("|")
    before, _, last = rest.partition("|")
    if (
        section not in (FILES, MESSAGES)
        or not (before.isascii() and before.isdigit())
        or len(before) > len(str(END))
        or int(before) > END
        or "\x00" in last
    ):
        raise invalid("cursor")
    return section, int(before), last


# -- Synapse's tables ------------------------------------------------------------------------


def _account_txn(txn: Any, user_id: str) -> dict[str, Any]:
    data: dict[str, Any] = {}
    txn.execute("SELECT creation_ts FROM users WHERE name = ?", (user_id,))
    if (row := txn.fetchone()) is not None and row[0] is not None:
        data["created_ts"] = int(row[0]) * 1000
    txn.execute("SELECT displayname, avatar_url FROM profiles WHERE full_user_id = ?", (user_id,))
    name, picture = txn.fetchone() or (None, None)
    data["profile"] = _there(name=name, avatar_url=picture)
    # The hidden ones are keys, not devices.
    txn.execute(
        "SELECT device_id, display_name, last_seen, user_agent FROM devices"
        " WHERE user_id = ? AND NOT hidden ORDER BY device_id",
        (user_id,),
    )
    data["devices"] = [
        _there(device_id=device_id, name=name, last_seen_ts=seen, app=app)
        for device_id, name, seen, app in txn.fetchall()
    ]
    txn.execute(
        "SELECT app_id, device_display_name, lang, data, ts FROM pushers WHERE user_name = ?"
        " ORDER BY ts",
        (user_id,),
    )
    data["reminders"] = [
        _there(app_id=app, device=device, lang=lang, gateway=_url(where), since_ts=ts)
        for app, device, lang, where, ts in txn.fetchall()
    ]
    data["settings"] = _settings_txn(txn, user_id)
    data["reminder_rules"] = _rules_txn(txn, user_id)
    txn.execute(
        "SELECT v.version, COUNT(k.session_id) FROM e2e_room_keys_versions AS v"
        " LEFT JOIN e2e_room_keys AS k ON k.user_id = v.user_id AND k.version = v.version"
        " WHERE v.user_id = ? AND v.deleted = 0 GROUP BY v.version ORDER BY v.version",
        (user_id,),
    )
    data["key_backups"] = [
        {"version": str(version), "keys": int(keys)} for version, keys in txn.fetchall()
    ]
    return data


def _there(**values: Any) -> dict[str, Any]:
    return {key: value for key, value in values.items() if value is not None}


def _url(data: Any) -> str | None:
    """Which push gateway wakes the phone, of a pusher's ``data``."""
    value = _json(data)
    url = value.get("url") if isinstance(value, dict) else None
    return url if isinstance(url, str) else None


def _json(text: Any) -> Any:
    try:
        return json.loads(text)
    except (TypeError, ValueError):
        return None


def _settings_txn(txn: Any, user_id: str) -> list[dict[str, Any]]:
    txn.execute(
        "SELECT NULL, account_data_type, content FROM account_data WHERE user_id = ?"
        " UNION ALL"
        " SELECT room_id, account_data_type, content FROM room_account_data WHERE user_id = ?",
        (user_id, user_id),
    )
    return [
        _there(room_id=room_id, type=kind) | _setting(str(kind), _json(content))
        for room_id, kind, content in sorted(txn.fetchall(), key=lambda row: (row[0] or "", row[1]))
    ]


def _setting(kind: str, content: Any) -> dict[str, Any]:
    """Secrets are kept as the Matrix specification has them or as a sealed record
    (contracts/formats/sealed-record.md)."""
    if not isinstance(content, dict):
        content = {}
    if kind.startswith(SECRETS) or "encrypted" in content or "ciphertext" in content:
        return {"encrypted": True}
    return {"content": content}


def _rules_txn(txn: Any, user_id: str) -> list[dict[str, Any]]:
    """What they changed about which messages remind them of themselves."""
    txn.execute(
        "SELECT rule_id, conditions, actions FROM push_rules WHERE user_name = ?", (user_id,)
    )
    rules = {
        str(rule): {"conditions": _json(conditions), "actions": _json(actions)}
        for rule, conditions, actions in txn.fetchall()
    }
    txn.execute("SELECT rule_id, enabled FROM push_rules_enable WHERE user_name = ?", (user_id,))
    for rule, enabled in txn.fetchall():
        rules.setdefault(str(rule), {})["enabled"] = bool(enabled)
    return [_there(rule_id=rule, **rules[rule]) for rule in sorted(rules)]


def _memberships_txn(txn: Any, user_id: str) -> list[tuple[str, str, int | None]]:
    txn.execute(
        "SELECT m.room_id, m.membership, e.origin_server_ts FROM local_current_membership AS m"
        " LEFT JOIN events AS e ON e.event_id = m.event_id"
        " WHERE m.user_id = ? ORDER BY m.room_id",
        (user_id,),
    )
    return [
        (str(room_id), str(membership), None if ts is None else int(ts))
        for room_id, membership, ts in txn.fetchall()
    ]


def _room_ids_txn(txn: Any, user_id: str, first: str) -> list[str]:
    """Sorted here: a database may sort them otherwise than the next page compares them."""
    txn.execute("SELECT room_id FROM local_current_membership WHERE user_id = ?", (user_id,))
    return sorted(room_id for (room_id,) in txn.fetchall() if room_id >= first)


def _files_txn(txn: Any, user_id: str, before: int, after: str, limit: int) -> list[Any]:
    txn.execute(
        "SELECT media_id, media_type, media_length, created_ts, upload_name"
        " FROM local_media_repository WHERE user_id = ?"
        " AND (created_ts < ? OR (created_ts = ? AND media_id > ?))"
        " ORDER BY created_ts DESC, media_id LIMIT ?",
        (user_id, before, before, after, limit),
    )
    return list(txn.fetchall())


def _sent_txn(
    txn: Any, user_id: str, room_id: str, before: int, look_at: int
) -> tuple[int, int | None, list[tuple[str, int]]]:
    """Of the last ``look_at`` events of the room before that one: how many there are, the
    oldest of them, None once there is none before, and which of them they sent."""
    txn.execute(
        "SELECT COUNT(*), MIN(stream_ordering) FROM (SELECT stream_ordering FROM events"
        " WHERE room_id = ? AND stream_ordering < ? ORDER BY stream_ordering DESC LIMIT ?)"
        " AS latest",
        (room_id, before, look_at),
    )
    looked, oldest = txn.fetchone()
    if not looked:
        return 0, None, []
    txn.execute(
        "SELECT event_id, stream_ordering FROM events WHERE room_id = ?"
        " AND stream_ordering < ? AND stream_ordering >= ? AND sender = ?"
        " AND state_key IS NULL AND NOT outlier AND type NOT IN (?, ?, ?)"
        " ORDER BY stream_ordering DESC LIMIT ?",
        (room_id, before, oldest, user_id, *NOT_SAID, PAGE),
    )
    sent = [(str(event_id), int(ordering)) for event_id, ordering in txn.fetchall()]
    return int(looked), int(oldest) if looked >= look_at else None, sent
