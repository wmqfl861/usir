# SPDX-License-Identifier: AGPL-3.0-only
"""Three people on the two servers of the development environment, and the
places where they write to each other.
"""

# The addresses are fixed ones of the development environment.
# ruff: noqa: S310

from __future__ import annotations

import json
import re
import time
import urllib.request
from dataclasses import dataclass
from pathlib import Path
from typing import Any

from lines import Line
from phones import CoreError, Phone, eventually

#: The mail of both servers ends up here (Mailpit).
INBOX = "http://127.0.0.1:8025/api/v1"
#: The channels that every community has from the beginning.
CHANNELS = {"general", "announcements", "files"}


@dataclass(frozen=True)
class Place:
    """Where people write: a private chat or a channel."""

    name: str
    #: What the phone of everybody who is in it calls it.
    calls: dict[str, str]
    #: Who may write there.
    writers: tuple[str, ...]
    #: The community, for a channel.
    community: str | None = None
    #: Whether it is a list of files, without anything else.
    is_files: bool = False

    @property
    def is_chat(self) -> bool:
        return self.community is None

    @property
    def is_for_admins(self) -> bool:
        """Whether only those who run the community may write there."""
        return not self.is_chat and self.writers == ("ada",)


class World:
    """Ada and Cleo have their accounts on the same server, Ben on the other one.

    Ada owns two communities, an open one and an encrypted one, and everybody
    has a private chat with everybody. All of it is made once and stays in
    `home`, for as many walks as there are.
    """

    def __init__(
        self, program: Path, library: Path, home: Path, *, has_lines: bool = False
    ) -> None:
        servers = {"ada": "hs1.usir.test", "ben": "hs2.usir.test", "cleo": "hs1.usir.test"}
        self.home = home
        self.phones = {
            name: Phone(program, library, home, name, server, Line() if has_lines else None)
            for name, server in servers.items()
        }
        self.places: dict[str, Place] = {}
        #: The accounts, by who has them.
        self.users: dict[str, str] = {}
        #: The communities, by their kind.
        self.communities: dict[str, str] = {}

    def open(self) -> None:
        kept = self.home / "world.json"
        for phone in self.phones.values():
            phone.start()
        if not kept.exists():
            kept.write_text(json.dumps(self._make(), indent=1))
        made = json.loads(kept.read_text())
        self.places = {place.name: place for place in self._places(made)}
        self.communities = made["communities"]
        for phone in self.phones.values():
            eventually(f"{phone.name} is connected", lambda it=phone: is_connected(it))
            self.users[phone.name] = phone.call("state")["user"]

    def close(self) -> None:
        for phone in self.phones.values():
            phone.quit()

    def _places(self, made: dict[str, Any]) -> list[Place]:
        everybody = tuple(self.phones)
        places = []
        for (one, other), calls in made["chats"]:
            calls = {who: f"chat|{chat}" for who, chat in calls.items()}
            places.append(Place(f"{one} and {other}", calls, (one, other)))
        for kind, community in made["communities"].items():
            for key, writers in (
                ("general", everybody),
                ("announcements", ("ada",)),
                ("files", everybody),
            ):
                calls = dict.fromkeys(everybody, f"channel|{community}|{key}")
                places.append(Place(f"{kind} {key}", calls, writers, community, key == "files"))
        return places

    # Everything here is what the user does in the app, too.

    def _make(self) -> dict[str, Any]:
        users = {phone.name: sign_up(phone) for phone in self.phones.values()}
        ada, *others = self.phones.values()
        communities = {}
        for kind, mode in (("open", "open"), ("closed", "approval")):
            made = ada.call("create", name=f"three phones, {kind}", mode=mode)
            communities[kind] = made
            link = eventually("its link", lambda it=made: community_of(ada, it).get("link"))
            for phone in others:
                phone.call("join" if mode == "open" else "apply", link=link)
            if mode == "approval":
                for phone in others:
                    user = users[phone.name]
                    eventually("an application", lambda it=made, who=user: _approve(ada, it, who))
            for phone in self.phones.values():
                eventually(
                    f"{phone.name} is in all channels of the {kind} community",
                    lambda it=made, who=phone: is_in(who, it),
                )
        chats = []
        names = list(self.phones)
        for one, other in ((0, 1), (0, 2), (1, 2)):
            one, other = self.phones[names[one]], self.phones[names[other]]
            mine = one.call("ask for a chat", user=users[other.name], note="hello")
            theirs = eventually(
                "the request", lambda to=other, by=users[one.name]: _chat_with(to, by)
            )
            other.call("accept", chat=theirs)
            chats.append(((one.name, other.name), {one.name: mine, other.name: theirs}))
        for phone in self.phones.values():
            eventually(
                f"the chats of {phone.name}",
                lambda it=phone: all(c["state"] == "active" for c in it.call("lists")["chats"]),
            )
        return {"communities": communities, "chats": chats}


def sign_up(phone: Phone) -> str:
    """Somebody new gets an account on the server of their phone. Gives their user ID."""
    address = f"{phone.name}-{time.time_ns()}@example.org"
    phone.call("code", server=phone.server, address=address)
    phone.call("log in", code=eventually("the mail with the code", lambda: _code(address)))
    eventually("the login", lambda: is_connected(phone))
    return phone.call("state")["user"]


def is_connected(phone: Phone) -> bool:
    state = phone.call("state")
    return state["phase"] == "signedIn" and state["connection"] == "connected"


def _code(address: str) -> str | None:
    with urllib.request.urlopen(f"{INBOX}/search?query=to:{address}") as answer:
        mails = json.load(answer)["messages"]
    if not mails:
        return None
    with urllib.request.urlopen(f"{INBOX}/message/{mails[0]['ID']}") as answer:
        return re.search(r"\b\d{6}\b", json.load(answer)["Text"]).group()


def community_of(phone: Phone, community: str) -> dict[str, Any]:
    """What `phone` shows of it."""
    all_of_them = phone.call("lists")["communities"]
    return next((one for one in all_of_them if one["id"] == community), {})


def is_in(phone: Phone, community: str) -> bool:
    """Whether its owner is a member, and in the three channels."""
    now = community_of(phone, community)
    return now.get("state") == "member" and now["channels"].keys() >= CHANNELS


def _chat_with(phone: Phone, user: str) -> str | None:
    chats = phone.call("lists")["chats"]
    return next((chat["id"] for chat in chats if chat["peer"] == user), None)


def _approve(phone: Phone, community: str, user: str) -> bool:
    try:
        phone.call("approve", community=community, user=user)
    except CoreError as error:
        if error.code != "USIR_CLIENT_NOT_FOUND":
            raise
        return False  # The application has not come yet.
    return True
