# SPDX-License-Identifier: AGPL-3.0-only
"""Objects one Synapse module offers to another module of the same homeserver.

Sub-packages of ``usir_synapse`` talk through ``ModuleContext``; a separate module such
as ``usir_synapse_dev`` has no context. It finds what a sub-package offers here, by
name, at request time (modules load in config order, so not at load time)::

    registry.provide(api, LOGIN_ISSUER, issuer)      # auth, during set-up
    issuer = registry.lookup(api, LOGIN_ISSUER)      # usir_synapse_dev, per request

Synapse hands every module the same ``ModuleApi``, which is the key.
"""

from __future__ import annotations

import weakref
from typing import Any

from synapse.module_api import ModuleApi

#: auth's ``LoginIssuer``: issues login tokens together with the login grant.
LOGIN_ISSUER = "auth.login_issuer"
#: auth's captured messages (development servers only): codes sent by email and SMS.
DEV_OUTBOX = "auth.dev_outbox"
#: usir_synapse_dev's switch of the DM rules (development servers only): an object with
#: the booleans ``rooms`` and ``two_person`` that ``dm`` reads on every check. A
#: release server has no such object, and every rule applies.
DM_RULES = "dev.dm_rules"

_OBJECTS: weakref.WeakKeyDictionary[ModuleApi, dict[str, Any]] = weakref.WeakKeyDictionary()


def provide(api: ModuleApi, name: str, obj: Any) -> None:
    entries = _OBJECTS.setdefault(api, {})
    if name in entries:
        raise RuntimeError(f"{name} is provided twice")
    entries[name] = obj


def lookup(api: ModuleApi, name: str) -> Any | None:
    return _OBJECTS.get(api, {}).get(name)
