# SPDX-License-Identifier: AGPL-3.0-only
"""An experiment, not to be merged: what piles up inside Synapse while it runs.

``GET /_soak`` answers how many objects of each kind there are, and how long every
container is that an object or a module of usir_synapse (or of Synapse) holds.
"""

from __future__ import annotations

import gc
import sys
from collections import Counter
from collections.abc import Sized
from typing import Any

from synapse.module_api import DirectServeJsonResource, ModuleApi

_SMALL = (str, bytes, bytearray, memoryview)


def _length(value: Any) -> int | None:
    if isinstance(value, _SMALL) or isinstance(value, type) or not isinstance(value, Sized):
        return None
    try:
        return len(value)
    except Exception:
        return None


def _attributes(thing: Any) -> dict[str, Any]:
    found = dict(getattr(thing, "__dict__", None) or {})
    for kind in type(thing).__mro__:
        slots = kind.__dict__.get("__slots__", ())
        for name in (slots,) if isinstance(slots, str) else slots:
            try:
                found.setdefault(name, getattr(thing, name))
            except AttributeError:
                continue
    return found


def look() -> dict[str, Any]:
    gc.unfreeze()  # Synapse hides what is there after its start from the collector.
    gc.collect()
    kinds: Counter[str] = Counter()
    sizes: dict[str, list[int]] = {}

    def note(where: str, value: Any) -> None:
        length = _length(value)
        if length is None:
            return
        entry = sizes.setdefault(where, [0, 0, 0])
        entry[0] += 1
        entry[1] += length
        entry[2] = max(entry[2], length)

    for thing in gc.get_objects():
        kind = type(thing)
        home = kind.__module__ if isinstance(kind.__module__, str) else "?"
        kinds[f"{home}.{kind.__qualname__}"] += 1
        if home.split(".")[0] in ("usir_synapse", "synapse"):
            for name, value in _attributes(thing).items():
                note(f"{home}.{kind.__qualname__}.{name}", value)
    for name, module in list(sys.modules.items()):
        if name.split(".")[0] == "usir_synapse":
            for attr, value in list(vars(module).items()):
                if not attr.startswith("__"):
                    note(f"module {name}.{attr}", value)
    usir = {k: v for k, v in sizes.items() if "usir_synapse" in k}
    other = {k: v for k, v in sizes.items() if "usir_synapse" not in k and v[1] >= 200}
    return {"kinds": dict(kinds.most_common(120)), "usir": usir, "synapse": other}


class Probe:
    def __init__(self, config: Any, api: ModuleApi) -> None:
        api.register_web_resource("/_soak", _Resource())

    @staticmethod
    def parse_config(config: Any) -> Any:
        return config


class _Resource(DirectServeJsonResource):
    isLeaf = True

    async def _async_render_GET(self, request: Any) -> tuple[int, Any]:
        return 200, look()
