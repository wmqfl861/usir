# SPDX-License-Identifier: AGPL-3.0-only
"""Reference implementation of contracts/formats/links.md (WP4).

User links, community links, the code of a face-to-face migration and the
hand-back of a third-party login: how to write them and how to read them. Like
identity_ref.py it exists only to generate and check contracts/testvectors/links/;
the core library (Rust) and the website implement the format on their own and
are tested against the vectors.
"""

from __future__ import annotations

import ipaddress
import pathlib
import re
from typing import Any

import usir_ref as ref
import yaml

ROOT = pathlib.Path(__file__).resolve().parents[3]

MAX_LINK_BYTES = 8192
MAX_USER_ID = 255
MAX_ADDRESSES = 4
MIGRATION_VERSION = 1
MIGRATION_KEY_BYTES = 32
STATE_BYTES = 32
MAX_ERROR_CHARS = 128

#: Path on the website, and host after "usir://", of each kind of link.
WEB_KINDS = {"/u": "user", "/c": "community", "/oidc": "oidc"}
APP_KINDS = {"u": "user", "c": "community", "m": "migration", "oidc": "oidc"}

# Kept as they are when writing a link: the unreserved characters of RFC 3986 and
# the three that account IDs and space IDs use.
_KEEP = frozenset("ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~@:!")
# May stand unencoded in a fragment (RFC 3986: pchar, "/" and "?").
_FRAGMENT = _KEEP | frozenset("$&'()*+,;=/?")
_HEX = frozenset("0123456789abcdefABCDEF")

_LOCALPART_RE = re.compile(r"[a-z0-9._=/+-]+")
_SERVER_NAME_RE = re.compile(r"([A-Za-z0-9.-]+|\[[0-9A-Fa-f:.]+\])(:[0-9]{1,5})?")
_DEVICE_ID_RE = re.compile(r"[A-Z2-7]{16}")
_SPACE_ID_RE = re.compile(r"![A-Za-z0-9_-]{43}")
_VERSION_RE = re.compile(r"0|[1-9][0-9]{0,8}")
_JWT_RE = re.compile(r"[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+")
# RFC 6749 section 4.2.2.1: the characters of an error code.
_ERROR_RE = re.compile(r"[\x20\x21\x23-\x5b\x5d-\x7e]+")


def constants() -> dict[str, str]:
    """website_domain and link_scheme from contracts/constants.yaml."""
    data = yaml.safe_load((ROOT / "contracts/constants.yaml").read_text(encoding="utf-8"))
    values = {c["name"]: c["value"] for c in data["constants"]}
    return {"website_domain": values["website_domain"], "link_scheme": values["link_scheme"]}


# ---------------------------------------------------------------------------
# Encoding


def encode_segment(text: str) -> str:
    """Percent-encodes everything but the unreserved characters and @ : !."""
    return "".join(c if c in _KEEP else "".join(f"%{b:02X}" for b in c.encode("utf-8")) for c in text)


def _percent_decode(text: str, plus_is_space: bool = False) -> str | None:
    """Decodes %XX (either case); None for a character a fragment cannot hold or bad UTF-8."""
    out = bytearray()
    i = 0
    while i < len(text):
        c = text[i]
        if c == "%":
            pair = text[i + 1 : i + 3]
            if len(pair) != 2 or not set(pair) <= _HEX:
                return None
            out.append(int(pair, 16))
            i += 3
            continue
        if c not in _FRAGMENT:
            return None
        out.append(0x20 if plus_is_space and c == "+" else ord(c))
        i += 1
    try:
        return out.decode("utf-8")
    except UnicodeDecodeError:
        return None


def decode_segment(text: str) -> str | None:
    return _percent_decode(text)


def encode_addresses(addresses: list[tuple[str, int]]) -> str:
    """1 byte 4 or 6, the 4 or 16 bytes of the address, the port as 2 bytes big-endian."""
    out = bytearray()
    for ip, port in addresses:
        address = ipaddress.ip_address(ip)
        out.append(address.version)
        out += address.packed
        out += port.to_bytes(2, "big")
    return ref.b64url(bytes(out))


def decode_addresses(text: str) -> list[dict[str, Any]] | None:
    data = _b64url(text)
    if data is None:
        return None
    entries: list[dict[str, Any]] = []
    i = 0
    while i < len(data):
        family = data[i]
        size = {4: 4, 6: 16}.get(family)
        if size is None or i + 1 + size + 2 > len(data):
            return None
        raw = data[i + 1 : i + 1 + size]
        port = int.from_bytes(data[i + 1 + size : i + 3 + size], "big")
        address = ipaddress.ip_address(raw)
        if port == 0 or not any(raw):
            return None
        if isinstance(address, ipaddress.IPv6Address) and address.ipv4_mapped is not None:
            return None
        entry = {"ip": str(address), "port": port}
        if entry in entries:
            return None
        entries.append(entry)
        i += 3 + size
    if not 1 <= len(entries) <= MAX_ADDRESSES:
        return None
    return entries


def _b64url(text: str) -> bytes | None:
    try:
        return ref.b64url_decode(text)
    except ValueError:
        return None


# ---------------------------------------------------------------------------
# Fields


def is_server_name(text: str) -> bool:
    return len(text) <= MAX_USER_ID and _SERVER_NAME_RE.fullmatch(text) is not None


def is_user_id(text: str) -> bool:
    """A Matrix user ID: "@", a localpart of [a-z0-9._=/+-], ":", a server name, at most 255 characters."""
    if len(text) > MAX_USER_ID or not text.startswith("@"):
        return False
    localpart, colon, server_name = text[1:].partition(":")
    return bool(colon) and _LOCALPART_RE.fullmatch(localpart) is not None and is_server_name(server_name)


def is_key(text: str, size: int = 32) -> bool:
    data = _b64url(text)
    return data is not None and len(data) == size


# ---------------------------------------------------------------------------
# Writing links


def user_link(domain: str, user_id: str, master_key: bytes, scheme: str | None = None) -> str:
    fragment = f"{encode_segment(user_id)}/{ref.b64url(master_key)}"
    return f"{scheme}://u#{fragment}" if scheme else f"https://{domain}/u#{fragment}"


def community_link(domain: str, server_name: str, space_id: str, scheme: str | None = None) -> str:
    fragment = f"{encode_segment(server_name)}/{encode_segment(space_id)}"
    return f"{scheme}://c#{fragment}" if scheme else f"https://{domain}/c#{fragment}"


def migration_link(scheme: str, user_id: str, device_id: str, key: bytes, addresses: list[tuple[str, int]]) -> str:
    segments = [str(MIGRATION_VERSION), encode_segment(user_id), device_id, ref.b64url(key), encode_addresses(addresses)]
    return f"{scheme}://m#{'/'.join(segments)}"


def oidc_redirect_uri(domain: str) -> str:
    return f"https://{domain}/oidc"


def oidc_hand_back(scheme: str, fragment: str) -> str:
    """What the callback page opens: the provider's fragment, unchanged."""
    return f"{scheme}://oidc#{fragment}"


# ---------------------------------------------------------------------------
# Reading links


_ASCII_LOWER = str.maketrans("ABCDEFGHIJKLMNOPQRSTUVWXYZ", "abcdefghijklmnopqrstuvwxyz")


def _lower(text: str) -> str:
    """ASCII letters only: str.lower() would also turn the Kelvin sign into "k"."""
    return text.translate(_ASCII_LOWER)


def _kind(link: str, domain: str, scheme: str) -> tuple[str, str | None] | None:
    before, hash_mark, fragment = link.partition("#")
    base = before.partition("?")[0]
    link_scheme, separator, rest = base.partition("://")
    if not separator:
        return None
    if _lower(link_scheme) == "https":
        slash = rest.find("/")
        host, path = (rest, "") if slash < 0 else (rest[:slash], rest[slash:])
        if _lower(host) != _lower(domain) or path not in WEB_KINDS:
            return None
        kind = WEB_KINDS[path]
    elif _lower(link_scheme) == _lower(scheme):
        if _lower(rest) not in APP_KINDS:
            return None
        kind = APP_KINDS[_lower(rest)]
    else:
        return None
    return kind, (fragment if hash_mark else None)


def parse(link: str, domain: str, scheme: str) -> dict[str, Any] | str:
    """The parsed link, or the reason it is not one: not_a_usir_link, too_long, malformed, unsupported_version."""
    if len(link.encode("utf-8")) > MAX_LINK_BYTES:
        return "too_long"
    found = _kind(link, domain, scheme)
    if found is None:
        return "not_a_usir_link"
    kind, fragment = found
    if not fragment:
        return "malformed"
    if kind == "oidc":
        return _parse_oidc(fragment)
    raw = fragment.split("/")
    if kind == "migration":
        version = decode_segment(raw[0])
        if version is None or _VERSION_RE.fullmatch(version) is None:
            return "malformed"
        if int(version) != MIGRATION_VERSION:
            return "unsupported_version"
    segments = [decode_segment(s) for s in raw]
    if any(s is None for s in segments):
        return "malformed"
    if kind == "user":
        if len(segments) != 2 or not is_user_id(segments[0]) or not is_key(segments[1]):
            return "malformed"
        return {"kind": "user", "user_id": segments[0], "master_key": segments[1]}
    if kind == "community":
        if len(segments) != 2 or not is_server_name(segments[0]) or _SPACE_ID_RE.fullmatch(segments[1]) is None:
            return "malformed"
        return {"kind": "community", "server_name": segments[0], "space_id": segments[1]}
    # migration
    if len(segments) != 5:
        return "malformed"
    _, user_id, device_id, key, addresses = segments
    entries = decode_addresses(addresses)
    if (
        not is_user_id(user_id)
        or _DEVICE_ID_RE.fullmatch(device_id) is None
        or not is_key(key, MIGRATION_KEY_BYTES)
        or entries is None
    ):
        return "malformed"
    return {
        "kind": "migration",
        "version": MIGRATION_VERSION,
        "user_id": user_id,
        "device_id": device_id,
        "key": key,
        "addresses": entries,
    }


def _parse_oidc(fragment: str) -> dict[str, Any] | str:
    fields: dict[str, str] = {}
    for part in fragment.split("&"):
        if not part:
            continue
        raw_name, _, raw_value = part.partition("=")
        name = _percent_decode(raw_name, plus_is_space=True)
        value = _percent_decode(raw_value, plus_is_space=True)
        if name is None or value is None:
            return "malformed"
        if name in ("state", "id_token", "error"):
            if name in fields:
                return "malformed"
            fields[name] = value
    state = fields.get("state")
    if state is None or not is_key(state, STATE_BYTES):
        return "malformed"
    if "error" in fields:
        error = fields["error"]
        if "id_token" in fields or len(error) > MAX_ERROR_CHARS or _ERROR_RE.fullmatch(error) is None:
            return "malformed"
        return {"kind": "oidc", "state": state, "error": error}
    token = fields.get("id_token")
    if token is None or _JWT_RE.fullmatch(token) is None:
        return "malformed"
    return {"kind": "oidc", "state": state, "id_token": token}
