# SPDX-License-Identifier: AGPL-3.0-only
"""What others see of an account or a community: the name and the picture it chose, and of a
community the description (admin-governance.yaml: ``Account``, ``KnownCommunity``, and the
``people`` and the ``community_before`` of a ``Report``).

A report says who it is about by their ID alone, and whoever wrote it knows them by their
name: "the one who calls himself ...". That a name or a picture breaks the rules, or is
somebody else's, nobody can judge either without seeing it.

Everybody can read the profile of an account of this server. In a room its member event
counts, which in a community may have another name and picture (R04-18): that is what the
people there see, and all that this server knows of another server's account. Whoever left
is shown as they were while they were in it. An operator has all of it on their server as it
is (docs/privacy/points.md).

All of it can be changed at any moment, and whoever expects a report will. So a report keeps
what there was to see when this server took it, and of whoever sent its messages also what
stood next to these (``then``); the operator is shown that where it is not what there is to
see now. The files of the pictures are kept with it, as far as they are here (``kept``), and
all of it goes with the content of the report.
"""

from __future__ import annotations

from collections.abc import Mapping
from typing import TYPE_CHECKING, Any

from usir_synapse.governance.communities import NAME, name_of
from usir_synapse.governance.guard import MEMBER, localpart_of
from usir_synapse.governance.kept import parse_mxc
from usir_synapse.governance.seen import PRESENT
from usir_synapse.governance.texts import to_store

if TYPE_CHECKING:
    from synapse.module_api import ModuleApi

    from usir_synapse.governance.reports import Report
    from usir_synapse.governance.seen import SeenRooms, State

#: ``Nickname`` of the contract: as long as Synapse lets a name be.
NAME_MAX = 256
#: ``MxcUri`` of common.yaml.
URI_MAX = 255
#: ``description`` of CommunityCard in common.yaml.
DESCRIPTION_MAX = 1000

TOPIC, AVATAR = "m.room.topic", "m.room.avatar"
#: The state events of a space that ``card_of`` reads.
CARD = ((NAME, ""), (TOPIC, ""), (AVATAR, ""))

#: A ``name`` and an ``avatar``, those of them that there are.
Look = dict[str, str]


def picture_of(uri: object) -> str | None:
    """The address of a picture, if it is one: whoever shows it chose what is there."""
    if not isinstance(uri, str) or len(uri) > URI_MAX or parse_mxc(uri) is None:
        return None
    return uri


def _content(event: Any) -> Mapping[str, Any]:
    content = getattr(event, "content", None)
    return content if isinstance(content, Mapping) else {}


def _look(name: object, picture: object) -> Look:
    look: Look = {}
    if isinstance(name, str) and name.strip():
        look["name"] = to_store(name[:NAME_MAX])
    avatar = picture_of(picture)
    if avatar is not None:
        look["avatar"] = avatar
    return look


def _look_of(member: Any) -> Look:
    content = _content(member)
    return _look(content.get("displayname"), content.get("avatar_url"))


def card_of(state: State) -> dict[str, str]:
    """The ``name``, the ``description`` and the ``avatar`` of a community, those it has."""
    topic = _content(state.get((TOPIC, ""))).get("topic")
    card = {
        "name": name_of(state.get((NAME, ""))),
        "description": to_store(topic.strip()[:DESCRIPTION_MAX])
        if isinstance(topic, str) and topic.strip()
        else None,
        "avatar": picture_of(_content(state.get((AVATAR, ""))).get("url")),
    }
    return {key: value for key, value in card.items() if value is not None}


class People:
    def __init__(self, api: ModuleApi, seen: SeenRooms) -> None:
        self._api = api
        self._seen = seen

    async def profile(self, user_id: str) -> Look:
        """What an account of this server looks like to everybody."""
        profile = await self._api.get_profile_for_user(localpart_of(user_id))
        return _look(profile.display_name, profile.avatar_url)

    async def _in_room(self, room_id: str, user_id: str) -> Look:
        state = await self._api.get_room_state(room_id, [(MEMBER, user_id)])
        member = state.get((MEMBER, user_id))
        if _content(member).get("membership") not in PRESENT:
            member = await self._seen.last_presence(user_id, room_id)
        return _look_of(member)

    async def _now(self, user_id: str, room_id: str | None) -> Look:
        look = {} if room_id is None else await self._in_room(room_id, user_id)
        if not look and self._api.is_mine(user_id):
            return await self.profile(user_id)
        return look

    async def _card(self, space_id: str, reporter: str | None) -> dict[str, str]:
        """A community as it is now; once nobody from here is in it, as it was when whoever
        reported it was."""
        if reporter is None:
            return card_of(await self._api.get_room_state(space_id, CARD))
        return card_of(await self._seen.state(reporter, space_id, CARD))

    @staticmethod
    def _met(report: Report) -> dict[str, str | None]:
        """The reported account and the senders of the messages, and the room where they
        were met. The one of a private chat is gone from the report once its content is
        deleted. The reporter is none of them: nobody reports messages of their own."""
        rooms: dict[str, str | None] = {}
        if report.target["kind"] == "dm":
            rooms[report.target["user_id"]] = report.target.get("room_id")
        for item in report.evidence:
            if "sender" in item:
                rooms.setdefault(item["sender"], item.get("room_id"))
        return rooms

    async def then(self, report: Report) -> dict[str, Any] | None:
        """For a new report to keep: what those in it look like, and what stood next to the
        messages that this server has, the last one first."""
        found = {
            user_id: [await self._now(user_id, room_id)]
            for user_id, room_id in self._met(report).items()
        }
        messages = sorted(
            (item for item in report.evidence if report.found_here(item)),
            key=lambda item: item.get("origin_server_ts", 0),
            reverse=True,
        )
        senders = await self._seen.senders([item["event_id"] for item in messages])
        for item in messages:
            member = senders.get(item["event_id"])
            if member is not None and member.state_key == item["sender"]:
                found[item["sender"]].append(_look_of(member))
        looks: dict[str, Any] = {}
        people = []
        for user_id, seen in found.items():
            different = [look for i, look in enumerate(seen) if look and look not in seen[:i]]
            if different:
                people.append({"user_id": user_id, "looks": different})
        if people:
            looks["people"] = people
        if report.target["kind"] == "community":
            space_id = report.target["community"]["space_id"]
            card = await self._card(space_id, report.reporter)
            if card:
                looks["community"] = card
        return looks or None

    async def of(self, report: Report) -> dict[str, Any]:
        """``people`` and ``community_before`` of ``Report`` in admin-governance.yaml."""
        kept = report.looks or {}
        looks_of = {person["user_id"]: person["looks"] for person in kept.get("people", ())}
        people = []
        for user_id, room_id in self._met(report).items():
            now = await self._now(user_id, room_id)
            person: dict[str, Any] = {"user_id": user_id, **now}
            before = [look for look in looks_of.get(user_id, ()) if look != now]
            if before:
                person["before"] = before
            if len(person) > 1:
                people.append(person)
        body: dict[str, Any] = {"people": people} if people else {}
        if "community" in kept:
            now = await self._card(report.target["community"]["space_id"], report.reporter)
            then = {key: value for key, value in kept["community"].items() if now.get(key) != value}
            if then:
                body["community_before"] = then
        return body
