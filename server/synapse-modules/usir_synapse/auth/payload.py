# SPDX-License-Identifier: AGPL-3.0-only
"""Reading the fields of request bodies. Error messages name the field, never its value."""

from __future__ import annotations

import unicodedata
from collections.abc import Iterable
from typing import Any

from synapse.module_api.errors import Codes, SynapseError

from usir_synapse.common.signing import b64url_decode

PAYLOAD_VERSION = 1
MAX_STRING = 4096
MAX_PASSPHRASE = 256


def missing(name: str) -> SynapseError:
    return SynapseError(400, f"{name} is missing", Codes.MISSING_PARAM)


def invalid(name: str) -> SynapseError:
    return SynapseError(400, f"{name} is invalid", Codes.INVALID_PARAM)


def version(body: dict[str, Any]) -> None:
    """Every body carries ``v``; this server speaks version 1."""
    if "v" not in body:
        raise missing("v")
    value = body["v"]
    if not isinstance(value, int) or isinstance(value, bool) or value != PAYLOAD_VERSION:
        raise invalid("v")


def is_text(value: str) -> bool:
    """JSON's ``\\u`` escapes can write two things that no keyboard gives and nothing after
    here can take: half of a surrogate pair, which UTF-8 cannot carry, and U+0000, which
    PostgreSQL refuses to store and even to compare."""
    try:
        return b"\x00" not in value.encode("utf-8")
    except UnicodeEncodeError:
        return False


def string(
    body: dict[str, Any], name: str, *, required: bool = False, max_length: int = MAX_STRING
) -> str | None:
    if name not in body or body[name] is None:
        if required:
            raise missing(name)
        return None
    value = body[name]
    if not isinstance(value, str) or not value or len(value) > max_length or not is_text(value):
        raise invalid(name)
    return value


def flag(body: dict[str, Any], name: str) -> bool:
    """An optional boolean: absent or ``null`` is false, anything but a boolean is invalid."""
    value = body.get(name)
    if value is None:
        return False
    if not isinstance(value, bool):
        raise invalid(name)
    return value


def choice(body: dict[str, Any], name: str, choices: Iterable[str]) -> str:
    value = string(body, name, required=True, max_length=64)
    if value not in tuple(choices):
        raise invalid(name)
    return value  # type: ignore[return-value]


def b64url_field(body: dict[str, Any], name: str, *, length: int) -> bytes:
    text = string(body, name, required=True, max_length=4 * length)
    try:
        raw = b64url_decode(text)  # type: ignore[arg-type]
    except ValueError:
        raise invalid(name) from None
    if len(raw) != length:
        raise invalid(name)
    return raw


def passphrase(body: dict[str, Any], name: str) -> str | None:
    """A login passphrase (login_guard.py) in the form it is compared in: normalized to
    NFKC, without white space at either end. Control characters, which no keyboard gives,
    are invalid."""
    given = string(body, name, max_length=MAX_PASSPHRASE)
    if given is None:
        return None
    text = unicodedata.normalize("NFKC", given).strip()
    if any(unicodedata.category(char) == "Cc" for char in text):
        raise invalid(name)
    return text


def user_id(body: dict[str, Any], name: str = "user_id") -> str | None:
    value = string(body, name, max_length=255)
    if value is not None and (not value.startswith("@") or ":" not in value):
        raise invalid(name)
    return value
