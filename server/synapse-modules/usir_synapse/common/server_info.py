# SPDX-License-Identifier: AGPL-3.0-only
"""``GET /_usir/client/v1/server_info``: what the app shows before login (C3, ``ServerInfo``).

The answer is assembled from the parts the sub-packages contribute at set-up::

    ctx.server_info.provide("registration", auth.registration_info, owner="wp1")
    ctx.server_info.provide("limits", community.limits, owner="wp2")

``registration``, ``relay``, ``directory``, ``announcements`` and ``contact`` have one
provider each.
``retention`` and ``limits`` are objects that several sub-packages fill, each with keys
of its own; two providers returning the same key is a bug and fails the request.
A part nobody provides keeps its default (no registration methods, no relay, no
directory, no announcements, no contact, empty objects).

Providers run on every request, because their values come from tunables that change
without a restart. They must be cheap, may be async, and must not depend on who asks:
the endpoint is public and the same for everyone.
"""

from __future__ import annotations

import copy
import importlib.metadata
import inspect
from collections.abc import Awaitable, Callable
from typing import Any

from usir_synapse.common.router import Call

PAYLOAD_VERSION = 1
SINGLE_SECTIONS: dict[str, Any] = {
    "registration": {"methods": [], "login_methods": [], "invite_code_required": False},
    "relay": {"available": False},
    "directory": False,
    "announcements": [],
    "contact": {},
}
MERGED_SECTIONS = ("retention", "limits")
Provider = Callable[[], Any | Awaitable[Any]]


def module_version() -> str:
    try:
        return importlib.metadata.version("usir-synapse")
    except importlib.metadata.PackageNotFoundError:  # running from a source checkout
        return "0.0.0+source"


class ServerInfo:
    def __init__(self, server_name: str, version: str | None = None) -> None:
        self._server_name = server_name
        self._version = version or module_version()
        self._single: dict[str, tuple[str, Provider]] = {}
        self._merged: dict[str, list[tuple[str, Provider]]] = {s: [] for s in MERGED_SECTIONS}

    def provide(self, section: str, provider: Provider, *, owner: str) -> None:
        if section in SINGLE_SECTIONS:
            if section in self._single:
                raise ValueError(f"server_info.{section} is provided by {self._single[section][0]}")
            self._single[section] = (owner, provider)
        elif section in self._merged:
            self._merged[section].append((owner, provider))
        else:
            known = sorted([*SINGLE_SECTIONS, *MERGED_SECTIONS])
            raise ValueError(f"server_info has no section {section!r}; sections: {known}")

    async def build(self) -> dict[str, Any]:
        info: dict[str, Any] = {
            "v": PAYLOAD_VERSION,
            "server_name": self._server_name,
            "module_version": self._version,
        }
        for section, default in SINGLE_SECTIONS.items():
            entry = self._single.get(section)
            info[section] = copy.deepcopy(default) if entry is None else await _run(entry[1])
        for section, providers in self._merged.items():
            merged: dict[str, Any] = {}
            for owner, provider in providers:
                part = await _run(provider)
                if not isinstance(part, dict):
                    raise TypeError(f"server_info.{section} provider of {owner} must return a dict")
                clash = sorted(set(part) & set(merged))
                if clash:
                    raise ValueError(f"server_info.{section}: {owner} provides {clash} again")
                merged.update(part)
            info[section] = merged
        return info

    async def handle(self, call: Call) -> tuple[int, dict[str, Any]]:
        return 200, await self.build()


async def _run(provider: Provider) -> Any:
    value = provider()
    if inspect.isawaitable(value):
        value = await value
    return value
