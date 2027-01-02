# SPDX-License-Identifier: AGPL-3.0-only
"""Somebody who writes to the user of a phone, for tests/e2e/wp9/android_friend.sh.

They have an account on hs2 of the development environment and the core library on this
machine, without the app's pages (app/test/three_phones/phone.dart). Each line of the standard
input says what they do, and each answer is a line as well:

    sign up NAME           their link
    open a community NAME  its link; everybody can join it
    accept the chat        somebody has asked them for a private chat
    tell the channel TEXT  they write this in the community's first channel
    tell everyone TEXT     the same, and the message mentions everyone there
    tell the chat TEXT     they write this in the private chat
    hear TEXT              the other one has written this in the private chat

The program ends when the input does, or when something does not work.
"""

from __future__ import annotations

import argparse
import signal
import sys
import tempfile
from collections.abc import Callable
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "tests/e2e/wp8/three_phones"))

from phones import Phone, eventually  # noqa: E402
from world import community_of, sign_up  # noqa: E402


class Friend:
    """The person, and what they have so far."""

    def __init__(self, phone: Phone) -> None:
        self.phone = phone
        self.community = self.chat = ""

    def sign_up(self, name: str) -> str:
        self.phone.start()
        sign_up(self.phone)
        self.phone.call("take the name", name=name)
        return self.phone.call("link")

    def open_community(self, name: str) -> str:
        self.community = self.phone.call("create", name=name, mode="open")
        eventually("the community with its channels", lambda: len(self._channels()) == 3)
        return community_of(self.phone, self.community)["link"]

    def _channels(self) -> dict[str, Any]:
        return community_of(self.phone, self.community).get("channels", {})

    def accept(self, _: str) -> None:
        self.chat = eventually("somebody who asks for a chat", lambda: self._chats("incoming"))
        self.phone.call("accept", chat=self.chat)

    def _chats(self, state: str) -> str | None:
        chats = self.phone.call("lists")["chats"]
        return next((chat["id"] for chat in chats if chat["state"] == state), None)

    def tell_channel(self, text: str) -> None:
        self._write(f"channel|{self.community}|general", text=text)

    def tell_everyone(self, text: str) -> None:
        self._write(f"channel|{self.community}|general", text=f"@all {text}", everyone=True)

    def tell_chat(self, text: str) -> None:
        self._write(f"chat|{self.chat}", text=text)

    def _write(self, place: str, **content: Any) -> None:
        self.phone.call("send", place=place, kind="text", **content)

    def hear(self, text: str) -> None:
        eventually(
            f"somebody who writes: {text}",
            lambda: any(c["last"] == text for c in self.phone.call("lists")["chats"]),
        )


DO: dict[str, Callable[[Friend, str], str | None]] = {
    "sign up": Friend.sign_up,
    "open a community": Friend.open_community,
    "accept the chat": Friend.accept,
    "tell the channel": Friend.tell_channel,
    "tell everyone": Friend.tell_everyone,
    "tell the chat": Friend.tell_chat,
    "hear": Friend.hear,
}


def main() -> None:
    parser = argparse.ArgumentParser(prog="friend.py", description=__doc__)
    parser.add_argument("--phone", type=Path, required=True, help="the program of a phone")
    parser.add_argument("--library", type=Path, required=True, help="the core library")
    arguments = parser.parse_args()
    # Whoever ends this program ends the phone with it.
    signal.signal(signal.SIGTERM, lambda *_: sys.exit())
    with tempfile.TemporaryDirectory(prefix="friend-") as home:
        phone = Phone(arguments.phone, arguments.library, Path(home), "friend", "hs2.usir.test")
        friend = Friend(phone)
        try:
            for line in sys.stdin:
                words = line.strip()
                what = next(what for what in DO if words.startswith(what))
                print(DO[what](friend, words.removeprefix(what).strip()) or "done", flush=True)
        finally:
            phone.kill()


if __name__ == "__main__":
    main()
