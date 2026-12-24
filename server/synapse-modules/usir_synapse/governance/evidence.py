# SPDX-License-Identifier: AGPL-3.0-only
"""Report evidence: what the reporter hands over, and this server's checks of it.

The three kinds of ``EvidenceSubmission`` (contracts/http/client-governance.yaml):

- ``megolm``: end-to-end encrypted events, each with the key of its own message. Each
  cited event is read from this server's own copy and checked as
  docs/adr/0003-report-evidence-decryption.md says (``megolm.check_event``). The keys
  serve only that check and are never stored or logged.
- ``room``: events of an unencrypted room, read from this server's own copy.
- ``direct``: messages of a private chat that only the reporter's phone can still tell
  about: they went over a direct connection, the server has deleted them since, or
  the phone has no key. Nobody can check them, so they stay ``unverified``, a lead only.

The checks give one ``EvidenceResult`` (contracts/http/public-governance.yaml) per
cited event or message, in request order. A check that fails is no error: the result
says ``failed`` and why, in a fixed word (``failure``). Events the reported person
redacted are ``failed`` with ``redacted``: Synapse serves them without their content,
so there is nothing to check. What the reporter got wrong is an error, 400
``USIR_GOVERNANCE_EVIDENCE_INVALID``: a message key that is not in the contract's
format, an event of the reporter's own (checked here), a room outside what is reported
(checked by the caller, ``reports``).

What a check reveals of an event, its type and content, is kept apart from the results
(``Sealed``): ``EvidenceKey`` encrypts it for the database, and only the admin API's
``decryptReportEvidence`` shows it. Nothing here logs keys, ciphertexts or content.
"""

from __future__ import annotations

import base64
import binascii
import json
import logging
import re
import secrets
from collections.abc import Container, Iterable, Mapping
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Protocol

from cryptography.exceptions import InvalidTag
from cryptography.hazmat.primitives import hashes
from cryptography.hazmat.primitives.ciphers.aead import AESGCM
from cryptography.hazmat.primitives.kdf.hkdf import HKDF
from synapse.module_api.errors import Codes, SynapseError

from usir_synapse.common.error_codes import USIR_GOVERNANCE_EVIDENCE_INVALID
from usir_synapse.common.errors import UsirError
from usir_synapse.common.service import AdminApiError
from usir_synapse.governance.communities import valid_room_id
from usir_synapse.governance.megolm import (
    ENCRYPTED,
    MegolmError,
    MessageKey,
    Status,
    check_event,
)
from usir_synapse.governance.texts import is_text

#: client-governance.yaml: at most 20 entries, and 20 events and messages in total.
MAX_ENTRIES = 20
MAX_CITED = 20
MAX_BODY = 4000
MAX_TS = 2**53 - 1
#: What a content is at most (``content`` of EvidenceResult): bytes as compact JSON, and
#: levels of objects and lists. An event has at most 64 KiB, but written out again its
#: content can take more room, up to four times that: ``1e15`` becomes
#: ``1000000000000000.0``, and a byte that is not UTF-8 the three of U+FFFD.
CONTENT_MAX = 4 * 65536
CONTENT_LEVELS = 32
EVENT_ID_RE = re.compile(r"\$[A-Za-z0-9._~+/=:-]+")
DIRECT_SENDERS = ("reported", "reporter")
UNVERIFIED = "unverified"
#: ``failure`` of an event the reported person redacted, and of an encrypted event
#: cited as ``room`` evidence.
REDACTED = "redacted"
ENCRYPTED_EVENT = "encrypted"

logger = logging.getLogger(__name__)

KEY_LABEL = b"usir:report-evidence:v1"
MIN_KEY_BYTES = 32
NONCE_BYTES = 12
SEALED_PREFIX = "1."


def invalid(name: str) -> SynapseError:
    return SynapseError(400, f"{name} is not valid", Codes.INVALID_PARAM)


def evidence_invalid(why: str) -> UsirError:
    return UsirError(USIR_GOVERNANCE_EVIDENCE_INVALID, why)


def compact(value: Any) -> bytes:
    """Compact JSON in UTF-8. ValueError for what cannot be: NaN, Infinity, and half of a
    surrogate pair, which JSON's ``\\u`` escapes allow."""
    text = json.dumps(value, ensure_ascii=False, allow_nan=False, separators=(",", ":"))
    return text.encode("utf-8")


def valid_event_id(value: Any) -> bool:
    return isinstance(value, str) and len(value) <= 255 and EVENT_ID_RE.fullmatch(value) is not None


# ---- What the reporter hands over -----------------------------------------------------


@dataclass(frozen=True)
class CitedEvent:
    """A cited event; ``key`` opens its message, for ``megolm`` evidence only."""

    event_id: str
    key: MessageKey | None = None


@dataclass(frozen=True)
class EventsSubmission:
    """``megolm`` (every event with its key) or ``room`` evidence: events of one room."""

    kind: str
    room_id: str
    events: tuple[CitedEvent, ...]


@dataclass(frozen=True)
class DirectMessage:
    #: ``from``: who wrote it, ``reported`` or ``reporter``.
    sender: str
    ts: int
    body: str


@dataclass(frozen=True)
class DirectSubmission:
    messages: tuple[DirectMessage, ...]

    kind = "direct"


Submission = EventsSubmission | DirectSubmission


def _cited(event_id: Any, name: str, seen: set[str]) -> str:
    if not valid_event_id(event_id):
        raise invalid(name)
    if event_id in seen:
        raise SynapseError(400, "an event is cited twice", Codes.INVALID_PARAM)
    seen.add(event_id)
    return str(event_id)


def _room_events(raw: Any, seen: set[str]) -> tuple[CitedEvent, ...]:
    """``event_ids`` of ``RoomEvidence``."""
    if not isinstance(raw, list) or not 1 <= len(raw) <= MAX_CITED:
        raise invalid("event_ids")
    return tuple(CitedEvent(_cited(event_id, "event_ids", seen)) for event_id in raw)


def _megolm_events(raw: Any, seen: set[str]) -> tuple[CitedEvent, ...]:
    """``events`` of ``MegolmEvidence``."""
    if not isinstance(raw, list) or not 1 <= len(raw) <= MAX_CITED:
        raise invalid("events")
    events = []
    for item in raw:
        if not isinstance(item, dict):
            raise invalid("events")
        event_id = _cited(item.get("event_id"), "events", seen)
        try:
            key = MessageKey.from_b64url(item.get("message_key"))
        except MegolmError:
            raise evidence_invalid("message_key is not the key of a Megolm message") from None
        events.append(CitedEvent(event_id, key))
    return tuple(events)


def _direct_messages(raw: Any) -> tuple[DirectMessage, ...]:
    if not isinstance(raw, list) or not 1 <= len(raw) <= MAX_CITED:
        raise invalid("messages")
    messages = []
    for item in raw:
        if not isinstance(item, dict):
            raise invalid("messages")
        sender, ts, body = item.get("from"), item.get("ts"), item.get("body")
        if (
            sender not in DIRECT_SENDERS
            or not isinstance(ts, int)
            or isinstance(ts, bool)
            or not 0 <= ts <= MAX_TS
            or not is_text(body, MAX_BODY)
        ):
            raise invalid("messages")
        messages.append(DirectMessage(sender, ts, body))
    return tuple(messages)


def parse_evidence(raw: Any) -> list[Submission]:
    """The ``evidence`` of a report request; 400 for anything the contract does not allow.

    A message key that is not in the contract's format is
    ``USIR_GOVERNANCE_EVIDENCE_INVALID``; the message never names the key.
    """
    if raw is None:
        return []
    if not isinstance(raw, list) or len(raw) > MAX_ENTRIES:
        raise invalid("evidence")
    entries: list[Submission] = []
    seen: set[str] = set()
    cited = 0
    for item in raw:
        if not isinstance(item, dict):
            raise invalid("evidence")
        kind = item.get("type")
        if kind in ("megolm", "room"):
            room_id = item.get("room_id")
            if not isinstance(room_id, str) or not valid_room_id(room_id):
                raise invalid("room_id")
            if kind == "megolm":
                events = _megolm_events(item.get("events"), seen)
            else:
                events = _room_events(item.get("event_ids"), seen)
            entries.append(EventsSubmission(kind, room_id, events))
            cited += len(events)
        elif kind == "direct":
            messages = _direct_messages(item.get("messages"))
            entries.append(DirectSubmission(messages))
            cited += len(messages)
        else:
            raise invalid("evidence")
    if cited > MAX_CITED:
        raise SynapseError(400, f"at most {MAX_CITED} events and messages", Codes.INVALID_PARAM)
    return entries


# ---- The checks --------------------------------------------------------------------------


class EventReader(Protocol):
    """``ctx.admin.event``: an event as this server stores it, in the client format;
    None when this server does not have it in that room."""

    async def event(self, room_id: str, event_id: str) -> Mapping[str, Any] | None: ...


@dataclass(frozen=True)
class Sealed:
    """What a check reveals of one event or message: shown only by ``decrypt``."""

    event_type: str | None
    content: Mapping[str, Any]

    def body(self) -> dict[str, Any]:
        body: dict[str, Any] = {"content": _plain(self.content)}
        if self.event_type is not None:
            body["event_type"] = self.event_type
        return body


@dataclass(frozen=True)
class Checked:
    """One ``EvidenceResult`` without its content, and the content apart."""

    result: dict[str, Any]
    sealed: Sealed | None

    @property
    def status(self) -> str:
        return str(self.result["status"])


def _plain(value: Any, levels: int = CONTENT_LEVELS) -> Any:
    """Synapse's frozen event content (immutable mappings, tuples) as plain JSON values.

    Null stands for the objects and lists deeper than ``levels``: no message needs them,
    and other readers of JSON give up on what goes very deep."""
    if isinstance(value, Mapping):
        return {str(k): _plain(v, levels - 1) for k, v in value.items()} if levels else None
    if isinstance(value, list | tuple):
        return [_plain(v, levels - 1) for v in value] if levels else None
    return value


def redacted(event: Mapping[str, Any]) -> bool:
    unsigned = event.get("unsigned")
    return isinstance(unsigned, Mapping) and "redacted_because" in unsigned


def _found(base: dict[str, Any], event: Mapping[str, Any]) -> dict[str, Any]:
    sender, ts = event.get("sender"), event.get("origin_server_ts")
    if isinstance(sender, str):
        base["sender"] = sender
    if isinstance(ts, int) and not isinstance(ts, bool) and 0 <= ts <= MAX_TS:
        base["origin_server_ts"] = ts
    return base


def _check_event(
    entry: EventsSubmission,
    cited: CitedEvent,
    event: Mapping[str, Any] | None,
    reporter: str | None,
    server_name: str,
) -> Checked:
    base: dict[str, Any] = {
        "type": entry.kind,
        "status": Status.NOT_FOUND.value,
        "verified_by": server_name,
        "room_id": entry.room_id,
        "event_id": cited.event_id,
    }
    if event is None or event.get("room_id") != entry.room_id:
        return Checked(base, None)
    base = _found(base, event)
    if redacted(event):
        return Checked({**base, "status": Status.FAILED.value, "failure": REDACTED}, None)
    if cited.key is not None:
        checked = check_event(cited.key, event, room_id=entry.room_id, reporter=reporter or "")
        if checked.status is not Status.VERIFIED or checked.event is None:
            return Checked(
                {**base, "status": checked.status.value, "failure": checked.reason}, None
            )
        content = checked.event.get("content")
        sealed = Sealed(str(checked.event["type"]), content if isinstance(content, Mapping) else {})
        return Checked({**base, "status": Status.VERIFIED.value}, sealed)
    event_type, content = event.get("type"), event.get("content")
    if event_type == ENCRYPTED:
        return Checked({**base, "status": Status.FAILED.value, "failure": ENCRYPTED_EVENT}, None)
    sealed = Sealed(
        event_type if isinstance(event_type, str) and event_type else None,
        content if isinstance(content, Mapping) else {},
    )
    return Checked({**base, "status": Status.VERIFIED.value}, sealed)


async def check_evidence(
    entries: Iterable[Submission],
    events: EventReader,
    *,
    reporter: str | None,
    server_name: str,
    unknown_rooms: Container[str] = (),
) -> list[Checked]:
    """Every cited event read from this server's copy and checked; direct messages as
    leads. An event of the reporter's own is an error of the request: it is found
    before anything is kept or answered. ``reporter`` is None for a report another
    server handed over, which names no reporter (that server checked). The events of
    ``unknown_rooms`` are not looked for: nobody can say what they belong to."""
    entries = list(entries)
    stored: dict[tuple[str, str], Mapping[str, Any] | None] = {}
    for entry in entries:
        if isinstance(entry, EventsSubmission):
            for cited in entry.events:
                if entry.room_id in unknown_rooms:
                    stored[(entry.room_id, cited.event_id)] = None
                    continue
                try:
                    event = await events.event(entry.room_id, cited.event_id)
                except AdminApiError as e:
                    # Synapse cannot serve some events, such as another server's invite
                    # of an account here: they count as not found.
                    logger.warning("could not read a cited event (%d)", e.code)
                    event = None
                if event is not None and event.get("room_id") != entry.room_id:
                    event = None
                if reporter is not None and event is not None and event.get("sender") == reporter:
                    raise evidence_invalid("reports cannot cite the reporter's own events")
                stored[(entry.room_id, cited.event_id)] = event
    results: list[Checked] = []
    for entry in entries:
        if isinstance(entry, EventsSubmission):
            for cited in entry.events:
                event = stored[(entry.room_id, cited.event_id)]
                results.append(_check_event(entry, cited, event, reporter, server_name))
        else:
            for message in entry.messages:
                result = {
                    "type": "direct",
                    "status": UNVERIFIED,
                    "from": message.sender,
                    "ts": message.ts,
                }
                results.append(Checked(result, Sealed(None, {"body": message.body})))
    return results


# ---- The evidence key --------------------------------------------------------------------


class EvidenceSealError(Exception):
    """Sealed evidence that this key cannot open: another key, or damaged."""


class EvidenceKey:
    """The module's own key for the content of checked evidence: AES-256-GCM, with a key
    derived from the configured secret (``governance.evidence_key`` or
    ``evidence_key_path``) and the report ID as associated data, so that sealed content
    cannot be moved to another report. The secret never goes into the database or a log.
    """

    def __init__(self, secret: bytes) -> None:
        if len(secret) < MIN_KEY_BYTES:
            raise ValueError(f"the evidence key needs at least {MIN_KEY_BYTES} bytes")
        key = HKDF(algorithm=hashes.SHA256(), length=32, salt=None, info=KEY_LABEL).derive(secret)
        self._aead = AESGCM(key)

    def __repr__(self) -> str:
        return "EvidenceKey(...)"

    @classmethod
    def parse(cls, text: str) -> EvidenceKey:
        """Base64, standard or URL-safe, padding optional; whitespace is ignored."""
        compact = "".join(text.split()).replace("-", "+").replace("_", "/")
        compact += "=" * (-len(compact) % 4)
        try:
            secret = base64.b64decode(compact, validate=True)
        except (binascii.Error, ValueError):
            raise ValueError("the evidence key must be base64") from None
        return cls(secret)

    @classmethod
    def from_config(cls, section: Mapping[str, Any]) -> EvidenceKey | None:
        """``evidence_key`` (base64) or ``evidence_key_path`` (a file holding it)."""
        inline, path = section.get("evidence_key"), section.get("evidence_key_path")
        if inline is not None and path is not None:
            raise ValueError("governance: give evidence_key or evidence_key_path, not both")
        if path is not None:
            if not isinstance(path, str):
                raise ValueError("governance.evidence_key_path must be a path")
            try:
                inline = Path(path).read_text(encoding="ascii")
            except (OSError, UnicodeDecodeError):
                raise ValueError("governance.evidence_key_path cannot be read") from None
        if inline is None:
            return None
        if not isinstance(inline, str):
            raise ValueError("governance.evidence_key must be base64")
        try:
            return cls.parse(inline)
        except ValueError as e:
            raise ValueError(f"governance.evidence_key: {e}") from None

    @staticmethod
    def _aad(report_id: str) -> bytes:
        return KEY_LABEL + b"\x00" + report_id.encode("ascii")

    def seal(self, report_id: str, items: list[Sealed | None]) -> str:
        """The content of a report's evidence, one item (or None) per result."""
        plain = compact([None if item is None else item.body() for item in items])
        nonce = secrets.token_bytes(NONCE_BYTES)
        sealed = nonce + self._aead.encrypt(nonce, plain, self._aad(report_id))
        return SEALED_PREFIX + base64.urlsafe_b64encode(sealed).decode("ascii").rstrip("=")

    def open(self, report_id: str, sealed: str) -> list[dict[str, Any] | None]:
        if not sealed.startswith(SEALED_PREFIX):
            raise EvidenceSealError("unknown format")
        text = sealed[len(SEALED_PREFIX) :]
        try:
            raw = base64.urlsafe_b64decode(text + "=" * (-len(text) % 4))
            plain = self._aead.decrypt(raw[:NONCE_BYTES], raw[NONCE_BYTES:], self._aad(report_id))
            items = json.loads(plain.decode("utf-8"))
        except (binascii.Error, ValueError, InvalidTag):
            raise EvidenceSealError("cannot be opened with this key") from None
        if not isinstance(items, list) or not all(i is None or isinstance(i, dict) for i in items):
            raise EvidenceSealError("unknown format")
        return items
