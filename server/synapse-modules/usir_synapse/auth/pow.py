# SPDX-License-Identifier: AGPL-3.0-only
"""Proof of work before registration: Argon2id puzzles (C3 ``Challenge``).

``POST /_usir/client/v1/auth/challenge`` hands out a puzzle; the app answers it in the
registration request as ``{"challenge_id": ..., "solution": ...}``. The app looks for
a ``solution`` (1 to 64 bytes of its choice, sent as base64url) such that::

    Argon2id(password = "usir:pow:v1" || solution, salt = params.salt,
             t = params.iterations, m = params.memory_kib KiB, p = 1, 32 bytes, v1.3)

starts with ``params.difficulty`` zero bits. Every try succeeds with probability
2^-difficulty, so the app needs 2^difficulty hashes on average and the server one.

Puzzles cost the server no storage: ``challenge_id`` carries the method, parameters,
expiry and salt, authenticated with a key that is new on every start (a restart voids
the puzzles out there; the app asks for a new one). Each puzzle is answered once: its
MAC is marked in the in-memory state store before the hash is computed, so a wrong
answer uses it up as well. An answer counts only if its parameters are at least the
current tunables, so raising the difficulty takes effect for the very next request.
"""

from __future__ import annotations

import hashlib
import hmac
import secrets
import struct
from collections.abc import Awaitable, Callable
from dataclasses import dataclass
from typing import Any

import nacl.pwhash.argon2id

from usir_synapse.common.error_codes import (
    USIR_AUTH_CHALLENGE_INVALID,
    USIR_AUTH_CHALLENGE_REQUIRED,
)
from usir_synapse.common.errors import UsirError
from usir_synapse.common.signing import b64url, b64url_decode
from usir_synapse.common.state import StateStore

ALG = "argon2id"
POW_LABEL = b"usir:pow:v1"
FORMAT_VERSION = 1
SALT_BYTES = 16
MAC_BYTES = 16
HASH_BYTES = 32
MAX_SOLUTION_BYTES = 64
#: The methods a puzzle can be for, in the order of their one-byte code.
METHODS = ("email", "phone", "google", "apple", "key")
_BODY = struct.Struct(">BBIHBQ16s")  # version, method, memory_kib, iterations, difficulty,
#                                       expires_ts, salt
_ID_BYTES = _BODY.size + MAC_BYTES

MIN_MEMORY_KIB = 8  # libsodium's lower bound
MAX_MEMORY_KIB = 1024 * 1024
MAX_ITERATIONS = 64
MAX_DIFFICULTY = 32

Runner = Callable[..., Awaitable[Any]]


@dataclass(frozen=True)
class PowParams:
    memory_kib: int
    iterations: int
    difficulty: int

    def __post_init__(self) -> None:
        if not MIN_MEMORY_KIB <= self.memory_kib <= MAX_MEMORY_KIB:
            raise ValueError(f"memory_kib must be within {MIN_MEMORY_KIB}..{MAX_MEMORY_KIB}")
        if not 1 <= self.iterations <= MAX_ITERATIONS:
            raise ValueError(f"iterations must be within 1..{MAX_ITERATIONS}")
        if not 0 <= self.difficulty <= MAX_DIFFICULTY:
            raise ValueError(f"difficulty must be within 0..{MAX_DIFFICULTY}")

    def at_least(self, minimum: PowParams) -> bool:
        return (
            self.memory_kib >= minimum.memory_kib
            and self.iterations >= minimum.iterations
            and self.difficulty >= minimum.difficulty
        )

    def public(self) -> dict[str, Any]:
        return {
            "alg": ALG,
            "memory_kib": self.memory_kib,
            "iterations": self.iterations,
            "difficulty": self.difficulty,
        }


@dataclass(frozen=True)
class Puzzle:
    method: str
    params: PowParams
    expires_ts: int
    salt: bytes
    mac: bytes


def pow_hash(solution: bytes, salt: bytes, params: PowParams) -> bytes:
    """The Argon2id hash of one try. CPU and memory heavy: run it in a thread."""
    return nacl.pwhash.argon2id.kdf(
        HASH_BYTES,
        POW_LABEL + solution,
        salt,
        opslimit=params.iterations,
        memlimit=params.memory_kib * 1024,
    )


def leading_zero_bits(data: bytes) -> int:
    bits = 0
    for byte in data:
        if byte == 0:
            bits += 8
            continue
        return bits + 8 - byte.bit_length()
    return bits


def solve(salt: bytes, params: PowParams, *, limit: int = 1 << 24) -> bytes:
    """Find a solution by counting up (tests and tools; the app does this on the phone)."""
    for counter in range(limit):
        solution = counter.to_bytes(8, "big")
        if leading_zero_bits(pow_hash(solution, salt, params)) >= params.difficulty:
            return solution
    raise RuntimeError("no solution found")


class ProofOfWork:
    def __init__(
        self,
        store: StateStore,
        clock_ms: Callable[[], int],
        run_in_thread: Runner,
        *,
        key: bytes | None = None,
    ) -> None:
        self._store = store
        self._clock_ms = clock_ms
        self._run_in_thread = run_in_thread
        self._key = key if key is not None else secrets.token_bytes(32)

    def issue(self, method: str, params: PowParams, ttl_ms: int) -> dict[str, Any]:
        """The body of the ``Challenge`` response."""
        expires_ts = self._clock_ms() + ttl_ms
        salt = secrets.token_bytes(SALT_BYTES)
        body = _BODY.pack(
            FORMAT_VERSION,
            METHODS.index(method),
            params.memory_kib,
            params.iterations,
            params.difficulty,
            expires_ts,
            salt,
        )
        challenge_id = b64url(body + self._mac(body))
        return {
            "v": 1,
            "challenge_id": challenge_id,
            "alg": ALG,
            "params": {
                "memory_kib": params.memory_kib,
                "iterations": params.iterations,
                "parallelism": 1,
                "hash_bytes": HASH_BYTES,
                "salt": b64url(salt),
                "difficulty": params.difficulty,
            },
            "expires_ts": expires_ts,
        }

    def _mac(self, body: bytes) -> bytes:
        return hmac.new(self._key, b"usir:pow-id:v1" + body, hashlib.sha256).digest()[:MAC_BYTES]

    def read(self, challenge_id: Any) -> Puzzle | None:
        """The puzzle behind a ``challenge_id`` this process issued, or None."""
        if not isinstance(challenge_id, str) or len(challenge_id) > 128:
            return None
        try:
            raw = b64url_decode(challenge_id)
        except ValueError:
            return None
        if len(raw) != _ID_BYTES:
            return None
        body, mac = raw[: _BODY.size], raw[_BODY.size :]
        if not hmac.compare_digest(mac, self._mac(body)):
            return None
        version, method, memory_kib, iterations, difficulty, expires_ts, salt = _BODY.unpack(body)
        if version != FORMAT_VERSION or method >= len(METHODS):
            return None
        try:
            params = PowParams(memory_kib, iterations, difficulty)
        except ValueError:
            return None
        return Puzzle(METHODS[method], params, expires_ts, salt, mac)

    async def verify(self, answer: Any, method: str, minimum: PowParams) -> None:
        """Accept an answer once, or raise ``USIR_AUTH_CHALLENGE_REQUIRED`` / ``_INVALID``."""
        if answer is None:
            raise UsirError(USIR_AUTH_CHALLENGE_REQUIRED)
        if not isinstance(answer, dict):
            raise UsirError(USIR_AUTH_CHALLENGE_INVALID, "challenge must be an object")
        puzzle = self.read(answer.get("challenge_id"))
        solution = _solution(answer.get("solution"))
        now = self._clock_ms()
        if puzzle is None or solution is None:
            raise UsirError(USIR_AUTH_CHALLENGE_INVALID, "unknown challenge or bad solution")
        if puzzle.method != method or puzzle.expires_ts <= now:
            raise UsirError(USIR_AUTH_CHALLENGE_INVALID, "challenge expired or for another method")
        if not puzzle.params.at_least(minimum):
            raise UsirError(USIR_AUTH_CHALLENGE_INVALID, "challenge easier than required now")
        uses = await self._store.incr(
            "pow:" + puzzle.mac.hex(), amount=1, ttl_ms=puzzle.expires_ts - now, now_ms=now
        )
        if uses != 1:
            raise UsirError(USIR_AUTH_CHALLENGE_INVALID, "challenge already answered")
        digest = await self._run_in_thread(pow_hash, solution, puzzle.salt, puzzle.params)
        if leading_zero_bits(digest) < puzzle.params.difficulty:
            raise UsirError(USIR_AUTH_CHALLENGE_INVALID, "wrong solution")


def _solution(value: Any) -> bytes | None:
    if not isinstance(value, str) or len(value) > 2 * MAX_SOLUTION_BYTES:
        return None
    try:
        raw = b64url_decode(value)
    except ValueError:
        return None
    return raw if 1 <= len(raw) <= MAX_SOLUTION_BYTES else None
