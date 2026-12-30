# SPDX-License-Identifier: AGPL-3.0-only
"""The rooms that this server lost by going back to a backup are back once somebody elsewhere
writes in them.

Whoever of this server began a private chat with somebody of another one since the backup, or
came into a community there, is still in the room for the other servers. What is written there
they go on sending, and take it for delivered. This server knows nothing of the room, and
Synapse drops what comes for it ("Ignoring PDU for unknown room_id"): messages are lost, and
nobody is told.

So the server that sent it is asked who is in the room. If somebody of this server is, who came
between the backup and the restore, they join again, and this server has the room back, with
everybody else who was in there. What was said since the backup, up to what came now, is found
by scrolling back, as it is for whoever joins a room.

A channel names the space of its community, which comes back the same way; the app joins the
other channels by itself. If somebody else of this server was in the community already before
the backup, Synapse has the rooms, and gets what is missing of one once something comes for it.
For the space nothing may come for long, as nobody writes in there. So when something comes for
a channel, its sender is asked for the latest events of the space as well.

Nobody can have a user of this server put into a room that they were not in. It takes their
join, and that shows

- the signature of this server, which covers the ID of the room. The key that it has now: one
  that was replaced may be in the hands of others;
- a time between a backup and its restore: ``after-restore.sql`` of the deployment notes the
  two, and a server that was never restored asks nobody anything;
- that nothing is known here of what they did in the room later, and that the account is older
  than the join: somebody else may have registered the name since.

They join through the server that created the room, whose name follows from the ID of the room,
if it answers. It knows best whether they are still in there.

Nor does it cost this server much: only who sent something is asked, and has to wait until that
is done before it can send more; the others do not wait. What it answers may be so long and no
longer, there is a limit for all in a minute as well, and nothing is kept but what is needed.
Asked in vain about a room, a server is left alone about it for a while.

Whom somebody here had asked for a private chat before the backup, and who accepted since, this
server still takes for invited. It has the room, but sends them nothing of what is written here,
and nobody is told. So after a restore the servers of all who are invited to a chat are asked
whether they are in it by now (``_ask_the_invited``), and if so, get what was written here in the
meantime (``tell_who_came``). In the communities of this server that is up to
``community.recovery``.

Other rooms that nobody elsewhere writes in, private chats and communities, the app misses, and
joins again. What stays lost: rooms with nobody of another server in them; the communities that
were created here since the backup; what is too large to be asked for, a community of some
thousands who were let in one by one. Whoever left a room between the backup and the restore may
be back in it if a server there says that they still are.

Not part of the module API: pinned together with Synapse 1.167.1 (requirements-dev.txt).
tests/community/test_synapse_two_servers.py and tests/e2e/wp2/test_recovery.py run it on two
servers.
"""

from __future__ import annotations

import logging
import random
import re
from collections import OrderedDict
from collections.abc import Awaitable, Callable, Iterable
from dataclasses import dataclass
from functools import partial
from types import SimpleNamespace
from typing import TYPE_CHECKING, Any
from urllib.parse import quote

from signedjson.key import get_verify_key
from signedjson.sign import verify_signed_json
from synapse.api.errors import HttpResponseException, SynapseError
from synapse.api.room_versions import RoomVersions
from synapse.crypto.event_signing import check_event_content_hash
from synapse.events.utils import prune_event
from synapse.federation.federation_base import event_from_pdu_json
from synapse.http.matrixfederationclient import JsonParser
from synapse.types import UserID, create_requester, get_domain_from_id
from synapse.util.async_helpers import concurrently_execute
from synapse.util.json import json_decoder, json_encoder

from usir_synapse.common.beginnings import take_first
from usir_synapse.common.rooms import RoomKind

if TYPE_CHECKING:
    from usir_synapse.common.context import ModuleContext

logger = logging.getLogger(__name__)

TASK = "ask_the_invited"

#: Every room of the product is of this version. The ID of a room is that of its first event.
ROOM_VERSION = RoomVersions.V12
ROOM_ID = re.compile(r"![A-Za-z0-9_-]{43}")
EVENT_ID = re.compile(r"\$[A-Za-z0-9_-]{43}")
CREATE, MEMBER, PARENT = "m.room.create", "m.room.member", "m.space.parent"

#: A join may have been under way when the backup was made.
UNDER_WAY_MS = 5 * 60_000
#: How many rooms are seen to at a time for one server, and how long it has for an answer.
AT_ONCE = 5
ANSWER_MS = 20_000
#: How long an answer may be, and an event in it. The state of a room takes 4.5 MB in a
#: community of 5000 that anybody may join.
MAX_ANSWER = 8 * 1024 * 1024
MAX_EVENT = 65_536
#: Of the answers that are longer than a private chat's, so much is read in a minute, from all
#: servers together.
SHORT_ANSWER = 128 * 1024
MAX_PER_MINUTE = 32 * 1024 * 1024
#: How many of the joins that may be lost are tried.
MOST_JOINS = 50
#: How many latest events a space may have. Synapse names up to ten.
MOST_LATEST = 20
#: In whose name a server is asked for them, at most.
MOST_NAMED = 5
#: A server that was asked about a room in vain is asked again after this time, and after twice
#: as long each time.
RETRY_MIN_MS = 60_000
RETRY_MAX_MS = 24 * 3_600_000
#: How many of these are kept in mind.
MOST_IN_VAIN = 10_000
#: The servers of those who are invited to a chat are asked soon after a start, for so long after
#: a restore. One that does not answer is asked again after a while, and after twice as long each
#: time.
ASK_AFTER_MS = 5_000
ASK_AGAIN_MIN_MS = 30_000
ASK_AGAIN_MAX_MS = 3_600_000
ASK_FOR_MS = 7 * 24 * 3_600_000
#: How long it takes at most until what another server has shows here, and after how long
#: Synapse has refused it.
ACCEPTED_S = 30
REFUSED_MS = 10_000
#: How long after that what somebody was just writing here is stored.
TELL_AFTER_MS = 5_000

#: Who is invited to a room, by whom.
INVITED = """
    SELECT state.room_id, state.state_key, invite.sender
    FROM current_state_events AS state
    INNER JOIN events AS invite ON invite.event_id = state.event_id
    WHERE state.type = 'm.room.member' AND state.membership = 'invite'
"""

Pdu = dict[str, Any]
#: By server: the rooms that somebody of it is invited to, and who invited them.
_Chats = dict[str, list[tuple[str, str]]]


@dataclass(frozen=True)
class _Gap:
    """What happened between these times, this server does not know."""

    backup_ts: int
    restored_ts: int


@dataclass(frozen=True)
class _Room:
    """What matters of the state of a room."""

    #: To join through, in this order.
    servers: tuple[str, ...] = ()
    #: The one that a channel belongs to.
    space_id: str | None = None
    #: Those that may be lost, as JSON.
    joins: tuple[str, ...] = ()


class _Answer(JsonParser):
    """Nothing is kept of an answer but what is picked from it as soon as it is read."""

    MAX_RESPONSE_SIZE = MAX_ANSWER

    def __init__(self, pick: Callable[[Any], Any], long: Callable[[int], None]) -> None:
        super().__init__()
        self._pick, self._long, self._length = pick, long, 0

    def write(self, data: bytes) -> int:
        self._length += len(data)
        if self._length > SHORT_ANSWER:
            self._long(len(data))
        return super().write(data)

    def finish(self) -> Any:
        """Synapse calls it in any case, also if the answer does not come to an end."""
        try:
            return self._pick(super().finish())
        finally:
            self._buffer.close()


class LostRooms:
    def __init__(self, ctx: ModuleContext) -> None:
        self._ctx = ctx
        self._hs: Any = getattr(ctx.api, "_hs", None)
        self._gaps: list[_Gap] = []
        #: By server and room: when it is asked again, and after which time the next time.
        self._in_vain: OrderedDict[tuple[str, str], tuple[int, int]] = OrderedDict()
        #: The rooms that a server is being asked about.
        self._under_way: set[str] = set()
        #: The spaces that lack nothing any more, and the rooms with no other space than these.
        self._up_to_date: set[str] = set()
        self._settled: set[str] = set()
        #: How much of long answers may be read until this time.
        self._left, self._until = 0, 0

    def install(self) -> None:
        if not hasattr(self._hs, "get_federation_server"):
            return  # a test double of ModuleApi
        server = self._hs.get_federation_server()
        self._handle = handle = server._handle_pdus_in_txn

        async def _handle_pdus_in_txn(origin: str, transaction: Any, request_time: int) -> Any:
            results = await handle(origin, transaction, request_time)
            try:
                await self.heard(origin, transaction.pdus)
            except Exception as e:
                logger.warning("could not see whether a room is lost: %s", type(e).__name__)
            return results

        server._handle_pdus_in_txn = _handle_pdus_in_txn

    async def load(self) -> None:
        """At start-up, once the tables are there."""

        def read(txn: Any) -> list[_Gap]:
            txn.execute("SELECT backup_ts, restored_ts FROM usir_common_restores")
            return [_Gap(*row) for row in txn.fetchall()]

        self._gaps = await self._ctx.api.run_db_interaction("usir_common_restores", read)
        if self._gaps:
            self._ctx.tasks.later(TASK, ASK_AFTER_MS, self._ask_the_invited)

    async def heard(self, server: str, pdus: Iterable[Pdu]) -> None:
        """Another server sent these events, and Synapse has seen to them."""
        await self._ctx.gate.wait()
        if not self._gaps or not self._ctx.policy.server_allowed(server):
            return
        latest = {room_id: pdu for pdu in pdus if _is_room_id(room_id := pdu.get("room_id"))}
        rooms = [room for room in latest.items() if room[0] not in self._settled]
        await concurrently_execute(lambda room: self._see_to(server, *room), rooms, AT_ONCE)

    # -- those who are invited to a chat ---------------------------------------

    async def _ask_the_invited(self) -> None:
        """Ask the servers of those who are invited to a private chat whether they are in it."""
        await self._ctx.gate.wait()
        rows = await self._ctx.api.run_db_interaction("usir_common_invited", _invited)
        chats: _Chats = {}
        for room_id, user_id, by in rows:
            if self._ctx.api.is_mine(by) and not self._ctx.api.is_mine(user_id):
                chats.setdefault(get_domain_from_id(user_id), []).append((room_id, by))
        await self._ask_about_chats(chats, ASK_AGAIN_MIN_MS)

    async def _ask_about_chats(self, chats: _Chats, wait_ms: int) -> None:
        """Ask each server about its chats, and again later about what it did not answer."""
        if self._ctx.clock_ms() > max(gap.restored_ts for gap in self._gaps) + ASK_FOR_MS:
            return
        await concurrently_execute(self._ask_server, chats.items(), AT_ONCE)
        if left := {server: rooms for server, rooms in chats.items() if rooms}:
            next_ms = min(2 * wait_ms, ASK_AGAIN_MAX_MS)
            self._ctx.tasks.later(TASK, wait_ms, lambda: self._ask_about_chats(left, next_ms))

    async def _ask_server(self, chats: tuple[str, list[tuple[str, str]]]) -> None:
        """Leaves in the list what is not known yet."""
        server, rooms = chats
        while rooms and self._ctx.policy.server_allowed(server):
            room_id, by = rooms[-1]
            if (await self._ctx.rooms.classify(room_id)).kind is RoomKind.DM:
                try:
                    await self._ask_about_chat(server, room_id, by)
                except Exception as e:  # it did not answer, or not as it should
                    logger.info("could not ask whether a chat was accepted: %s", type(e).__name__)
                    return
            rooms.pop()

    async def _ask_about_chat(self, server: str, room_id: str, by: str) -> None:
        try:
            event_ids = await self._latest_in(server, room_id, [by])
        except HttpResponseException as e:
            if e.code != 404:
                raise
            return  # nobody of it is in there
        if not event_ids:
            return
        await self._get_missing(server, room_id, event_ids)
        for _ in range(ACCEPTED_S):  # Synapse goes on with what it was given by itself
            if await self._is_in(server, room_id):
                logger.info("a private chat was accepted since a backup")
                tell_who_came(self._hs, self._ctx.tasks.later, room_id)
                return
            await self._ctx.api.sleep(1)
        raise ValueError("it does not show that anybody accepted")

    # -- one room --------------------------------------------------------------

    async def _see_to(self, server: str, room_id: str, latest: Pdu) -> None:
        """Get a room back, if it is lost, from a server that has this event as one of the
        latest there; and then its space, or what is missing of that."""
        if await self._is_in(self._hs.hostname, room_id):
            found = await self._space_of(server, room_id)
        else:
            bring_back = partial(self._bring_back, server, room_id, latest)
            found = await self._ask_about(server, room_id, bring_back)
        if found is None:
            return
        space_id, user_ids = found
        if space_id is not None and space_id not in self._up_to_date:
            see_to_space = partial(self._see_to_space, server, space_id, user_ids)
            await self._ask_about(server, space_id, see_to_space)

    async def _ask_about[T](
        self, server: str, room_id: str, ask: Callable[[], Awaitable[T | None]]
    ) -> T | None:
        """Ask a server about a room, unless one is being asked, or this one was a short while
        ago, in vain."""
        key, now = (server, room_id), self._ctx.clock_ms()
        not_before, wait_ms = self._in_vain.get(key, (0, RETRY_MIN_MS))
        if room_id in self._under_way or now < not_before:
            return None
        self._under_way.add(room_id)
        result = None
        try:
            result = await ask()
        except Exception as e:  # it did not answer, or not as it should
            if not _refused(e):
                logger.warning("could not see to a room that may be lost: %s", type(e).__name__)
        finally:
            self._under_way.remove(room_id)
        if result is None:
            self._in_vain[key] = (now + wait_ms, min(2 * wait_ms, RETRY_MAX_MS))
            self._in_vain.move_to_end(key)
            if len(self._in_vain) > MOST_IN_VAIN:
                self._in_vain.popitem(last=False)
        else:
            self._in_vain.pop(key, None)
        return result

    async def _bring_back(
        self, server: str, room_id: str, latest: Pdu
    ) -> tuple[str | None, list[str]] | None:
        """If the room is back: its space, if it has one, and who is in there again."""
        room = await self._state(server, room_id, latest)
        user_id = await self._get_back(room)
        return None if user_id is None else (room.space_id, [user_id])

    async def _space_of(self, server: str, room_id: str) -> tuple[str, list[str]] | None:
        """If there may be something to do about the space of a room that this server is in:
        that space, and some of this server who are in the room."""
        state = await self._ctx.api.get_room_state(room_id, [(PARENT, None)])
        parents = [event for event in state.values() if not self._ctx.api.is_mine(event.sender)]
        space_id = _space_in(event.state_key for event in parents)
        if space_id is None or space_id in self._up_to_date:
            self._settled.add(room_id)
            return None
        # Who is in a room is the business of nobody who is not.
        if not await self._is_in(server, room_id):
            return None
        users = await self._hs.get_datastores().main.get_local_users_in_room(room_id)
        return space_id, random.sample(users, min(len(users), MOST_NAMED))

    async def _see_to_space(self, server: str, space_id: str, user_ids: list[str]) -> bool | None:
        """Get a space back, or what is missing of it. True once nothing is."""
        event_ids = await self._latest_in(server, space_id, user_ids)
        if not event_ids:
            return None
        if not await self._is_in(self._hs.hostname, space_id):
            latest = await self._get_event(server, event_ids[0])
            if await self._bring_back(server, space_id, latest) is None:
                return None
        elif await self._get_missing(server, space_id, event_ids):
            logger.info("getting what is missing of a space since a backup")
            return None  # the next time it shows whether that worked
        self._up_to_date.add(space_id)
        return True

    async def _get_missing(self, server: str, room_id: str, event_ids: list[str]) -> bool:
        """Get those of these events that are missing in a room that this server is in. Whether
        any was."""
        if missing := await self._not_here(event_ids):
            # As if it had just sent them: Synapse goes on to get what came before.
            pdus = [await self._get_event(server, event_id) for event_id in missing]
            await self._handle(server, SimpleNamespace(pdus=pdus), self._ctx.clock_ms())
            again = partial(self._take_first, server, room_id, missing)
            self._ctx.tasks.later(f"take_first_{room_id}_{server}", REFUSED_MS, again)
        return bool(missing)

    async def _take_first(self, server: str, room_id: str, event_ids: list[str]) -> None:
        """Those of these events that are still missing Synapse has refused, if nobody has what
        came before them any more."""
        for event_id in await self._not_here(event_ids):
            got = await self._hs.get_federation_client().get_pdu([server], event_id, ROOM_VERSION)
            if got is not None and got.pdu.room_id == room_id:
                await take_first(self._hs, server, got.pdu)

    async def _not_here(self, event_ids: list[str]) -> list[str]:
        here = await self._hs.get_datastores().main.have_events_in_timeline(event_ids)
        return [event_id for event_id in event_ids if event_id not in here]

    async def _latest_in(self, server: str, room_id: str, user_ids: list[str]) -> list[str]:
        """The latest events in a room. A server names them to whoever wants to join, and may
        do so: not to those who were removed since the backup."""
        for user_id in user_ids:
            join = f"make_join/{quote(room_id, safe='')}/{quote(user_id, safe='')}"
            try:
                latest = await self._ask(server, join, _latest_events, ver=ROOM_VERSION.identifier)
            except HttpResponseException as e:
                if not _refused(e):
                    raise
            else:
                return list(latest)
        return []

    async def _is_in(self, server: str, room_id: str) -> bool:
        return bool(await self._hs.get_datastores().main.is_host_joined(room_id, server))

    async def _get_back(self, room: _Room) -> str | None:
        """Whoever can joins again, and with them the room is back, as it is now, with
        everybody who is in there. Returns who it was."""
        for text in room.joins:
            try:
                join = _event(json_decoder.decode(text))
                if not await self._is_lost(join):
                    continue
                # Not before: the policy gets in touch with servers that it does not know, and
                # anybody can make up a room with any name in it.
                if not all(map(self._ctx.policy.server_allowed, room.servers)):
                    return None
                await self._join_again(join, room.servers)
                return str(join.state_key)
            except Exception as e:
                if isinstance(e, SynapseError) and e.code >= 500:
                    raise  # no server answers
                # This server did not sign it, say, or they are not let in. The next one may be.
                logger.debug("somebody is not back in a room: %s", type(e).__name__)
        return None

    async def _join_again(self, join: Any, servers: tuple[str, ...]) -> None:
        """They are called in there what they were called."""
        await self._hs.get_room_member_handler().update_membership(
            requester=create_requester(join.state_key),
            target=UserID.from_string(join.state_key),
            room_id=join.room_id,
            action="join",
            remote_room_hosts=[*servers],
            content={key: value for key, value in join.content.items() if key != "membership"},
            ratelimit=False,
        )
        logger.info("somebody is back in a room that was lost since a backup")

    # -- who is in there -------------------------------------------------------

    async def _state(self, server: str, room_id: str, latest: Pdu) -> _Room:
        """The state of a room with its latest event."""
        what, before = f"state/{quote(room_id, safe='')}", _event(latest).event_id
        pick = partial(self._pick, server, room_id, latest)
        room: _Room = await self._ask(server, what, pick, event_id=before)
        return room

    def _pick(self, server: str, room_id: str, latest: Pdu, answer: Any) -> _Room:
        state = {(pdu["type"], pdu["state_key"]): pdu for pdu in answer["pdus"]}
        if "state_key" in latest:  # the answer is from before it
            state[latest["type"], latest["state_key"]] = latest
        create = _event(state[CREATE, ""])
        if create.room_id != room_id or create.sender == self._ctx.service.user_id:
            return _Room()
        servers = dict.fromkeys([get_domain_from_id(create.sender), server])
        joins = [pdu for pdu in state.values() if self._may_be_lost(room_id, pdu)]
        # Any of them: of many who registered since the backup, no account is there any more.
        some = random.sample(joins, min(len(joins), MOST_JOINS))
        return _Room(
            servers=tuple(host for host in servers if host != self._hs.hostname),
            space_id=_space_in(key for event_type, key in state if event_type == PARENT),
            joins=tuple(text for pdu in some if len(text := json_encoder.encode(pdu)) <= MAX_EVENT),
        )

    def _may_be_lost(self, room_id: str, pdu: Pdu) -> bool:
        user_id, sent = pdu["state_key"], pdu["origin_server_ts"]
        return (
            pdu["type"] == MEMBER
            and pdu["content"].get("membership") == "join"
            and pdu["sender"] == user_id
            and self._ctx.api.is_mine(user_id)
            and pdu["room_id"] == room_id
            and any(g.backup_ts - UNDER_WAY_MS <= sent < g.restored_ts for g in self._gaps)
        )

    async def _is_lost(self, join: Any) -> bool:
        # Raises unless this server signed it.
        signed, key = prune_event(join).get_pdu_json(), get_verify_key(self._hs.signing_key)
        verify_signed_json(signed, self._hs.hostname, key)
        if not check_event_content_hash(join):
            return False
        user = await self._ctx.api.get_userinfo_by_id(join.state_key)
        if user is None or user.is_deactivated:
            return False
        if user.creation_ts * 1000 > join.origin_server_ts:
            return False
        store = self._hs.get_datastores().main
        _, event_id = await store.get_local_current_membership_for_user_in_room(
            join.state_key, join.room_id
        )
        known = event_id and await store.get_event(event_id, allow_none=True)
        return not known or known.origin_server_ts < join.origin_server_ts

    def _long(self, length: int) -> None:
        """So much more of a long answer is here."""
        if (now := self._ctx.clock_ms()) >= self._until:
            self._left, self._until = MAX_PER_MINUTE, now + 60_000
        self._left -= length
        if self._left < 0:
            raise ValueError("enough for this minute")

    async def _get_event(self, server: str, event_id: str) -> Pdu:
        pdu: Pdu = await self._ask(server, f"event/{quote(event_id, safe='')}", _only_event)
        return pdu

    async def _ask(self, server: str, what: str, pick: Callable[[Any], Any], **args: str) -> Any:
        return await self._hs.get_federation_transport_client().client.get_json(
            server,
            f"/_matrix/federation/v1/{what}",
            args=args,
            retry_on_dns_fail=False,
            timeout=ANSWER_MS,
            ignore_backoff=True,  # it is up: it has just sent something
            parser=_Answer(pick, self._long),
        )


def tell_who_came(hs: Any, later: Callable[[str, int, Any], None], room_id: str) -> None:
    """It has just shown that somebody of another server is in a room since the backup. What was
    written here before that, this server has not sent them, nor what somebody is writing at this
    moment. They ask for it once they get an event that follows it. That is the next one of this
    server, or else one that no app is shown. Synapse does the same after a join."""

    async def tell() -> None:
        store = hs.get_datastores().main
        try:
            ends = await store.get_events(await store.get_latest_event_ids_in_room(room_id))
            servers = [get_domain_from_id(event.sender) for event in ends.values()]
            if len(servers) > 1 and hs.hostname in servers:
                await hs.get_event_creation_handler()._send_dummy_event_after_room_join(room_id)
        except Exception as e:  # they get it with the next one
            logger.warning("could not send what was written meanwhile: %s", type(e).__name__)

    later(f"tell_who_came_{room_id}", TELL_AFTER_MS, tell)


def _invited(txn: Any) -> list[tuple[str, str, str]]:
    txn.execute(INVITED)
    return [(row[0], row[1], row[2]) for row in txn.fetchall()]


def _refused(error: Exception) -> bool:
    """As that server has it, nobody of this one is in there any more, or they may not come in:
    they left, or were removed, since the backup. Nothing is wrong with that."""
    return isinstance(error, HttpResponseException) and error.code == 403


def _is_room_id(value: Any) -> bool:
    return isinstance(value, str) and ROOM_ID.fullmatch(value) is not None


def _space_in(state_keys: Iterable[Any]) -> str | None:
    return next(filter(_is_room_id, state_keys), None)


def _latest_events(answer: Any) -> list[str]:
    event_ids = answer["event"]["prev_events"]
    if len(event_ids) > MOST_LATEST or not all(map(EVENT_ID.fullmatch, event_ids)):
        raise ValueError("not the IDs of some events")
    return list(event_ids)


def _only_event(answer: Any) -> Pdu:
    [pdu] = answer["pdus"]
    if len(json_encoder.encode(pdu)) > MAX_EVENT:
        raise ValueError("longer than an event may be")
    return dict(pdu)


def _event(pdu: Pdu) -> Any:
    return event_from_pdu_json(pdu, ROOM_VERSION)
