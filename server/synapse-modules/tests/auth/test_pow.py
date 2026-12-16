# SPDX-License-Identifier: AGPL-3.0-only
"""The Argon2id proof of work: issuing, answering once, and the contract's example."""

from __future__ import annotations

from pathlib import Path
from typing import Any

import pytest
import yaml
from synapse.module_api.errors import SynapseError

from usir_synapse.auth.pow import (
    HASH_BYTES,
    PowParams,
    ProofOfWork,
    leading_zero_bits,
    pow_hash,
    solve,
)
from usir_synapse.common.signing import b64url, b64url_decode
from usir_synapse.common.state import MemoryStateStore
from usir_synapse.common.testing import START_MS, FakeClock, resolve

CHEAP = PowParams(memory_kib=1024, iterations=1, difficulty=3)
CONTRACT = Path(__file__).resolve().parents[4] / "contracts" / "http" / "client-auth.yaml"


async def run(f: Any, *args: Any) -> Any:
    return f(*args)


@pytest.fixture
def clock() -> FakeClock:
    return FakeClock()


@pytest.fixture
def pow_(clock: FakeClock) -> ProofOfWork:
    return ProofOfWork(MemoryStateStore(), lambda: clock.now_ms, run, key=b"k" * 32)


def answer_for(puzzle: dict[str, Any], *, wrong: bool = False) -> dict[str, Any]:
    params = puzzle["params"]
    salt = b64url_decode(params["salt"])
    pow_params = PowParams(params["memory_kib"], params["iterations"], params["difficulty"])
    solution = solve(salt, pow_params)
    if wrong:  # the first counter value that does not solve it
        for counter in range(1000):
            candidate = counter.to_bytes(8, "big")
            if leading_zero_bits(pow_hash(candidate, salt, pow_params)) < params["difficulty"]:
                solution = candidate
                break
    return {"challenge_id": puzzle["challenge_id"], "solution": b64url(solution)}


def code_of(
    pow_: ProofOfWork, answer: Any, method: str = "email", minimum: PowParams = CHEAP
) -> str:
    with pytest.raises(SynapseError) as raised:
        resolve(pow_.verify(answer, method, minimum))
    return str(raised.value.errcode)


def test_a_puzzle_names_everything_the_app_needs(pow_: ProofOfWork) -> None:
    puzzle = pow_.issue("email", CHEAP, 60_000)
    assert puzzle["v"] == 1 and puzzle["alg"] == "argon2id"
    assert puzzle["expires_ts"] == START_MS + 60_000
    params = puzzle["params"]
    assert params == {
        "memory_kib": 1024,
        "iterations": 1,
        "parallelism": 1,
        "hash_bytes": HASH_BYTES,
        "salt": params["salt"],
        "difficulty": 3,
    }
    assert len(b64url_decode(params["salt"])) == 16
    assert pow_.issue("email", CHEAP, 60_000)["params"]["salt"] != params["salt"]


def test_a_solved_puzzle_is_accepted_once(pow_: ProofOfWork) -> None:
    answer = answer_for(pow_.issue("email", CHEAP, 60_000))
    resolve(pow_.verify(answer, "email", CHEAP))
    assert code_of(pow_, answer) == "USIR_AUTH_CHALLENGE_INVALID"


def test_a_wrong_solution_uses_the_puzzle_up(pow_: ProofOfWork) -> None:
    puzzle = pow_.issue("email", CHEAP, 60_000)
    assert code_of(pow_, answer_for(puzzle, wrong=True)) == "USIR_AUTH_CHALLENGE_INVALID"
    assert code_of(pow_, answer_for(puzzle)) == "USIR_AUTH_CHALLENGE_INVALID"


def _tampered(challenge_id: str) -> str:
    """The same ID with one bit of its MAC flipped (editing the text could leave it as it was)."""
    raw = bytearray(b64url_decode(challenge_id))
    raw[-1] ^= 1
    return b64url(bytes(raw))


def test_no_answer_and_malformed_answers(pow_: ProofOfWork) -> None:
    good = answer_for(pow_.issue("email", CHEAP, 60_000))
    assert code_of(pow_, None) == "USIR_AUTH_CHALLENGE_REQUIRED"
    for bad in (
        "x",
        [],
        {},
        {"challenge_id": good["challenge_id"]},
        {"challenge_id": good["challenge_id"], "solution": ""},
        {"challenge_id": good["challenge_id"], "solution": "a+b/"},
        {"challenge_id": good["challenge_id"], "solution": b64url(b"x" * 65)},
        {"challenge_id": "AAAA", "solution": good["solution"]},
        {"challenge_id": _tampered(good["challenge_id"]), "solution": good["solution"]},
        {"challenge_id": 5, "solution": good["solution"]},
    ):
        assert code_of(pow_, bad) == "USIR_AUTH_CHALLENGE_INVALID", bad
    resolve(pow_.verify(good, "email", CHEAP))  # the malformed tries did not use it up


def test_a_puzzle_is_for_one_method(pow_: ProofOfWork) -> None:
    answer = answer_for(pow_.issue("email", CHEAP, 60_000))
    assert code_of(pow_, answer, method="key") == "USIR_AUTH_CHALLENGE_INVALID"


def test_puzzles_expire(pow_: ProofOfWork, clock: FakeClock) -> None:
    answer = answer_for(pow_.issue("email", CHEAP, 60_000))
    clock.advance(60_000)
    assert code_of(pow_, answer) == "USIR_AUTH_CHALLENGE_INVALID"


def test_raising_the_difficulty_voids_easier_puzzles(pow_: ProofOfWork) -> None:
    answer = answer_for(pow_.issue("email", CHEAP, 60_000))
    harder = PowParams(CHEAP.memory_kib, CHEAP.iterations, CHEAP.difficulty + 1)
    assert code_of(pow_, answer, minimum=harder) == "USIR_AUTH_CHALLENGE_INVALID"
    more_memory = PowParams(2048, CHEAP.iterations, CHEAP.difficulty)
    assert code_of(pow_, answer, minimum=more_memory) == "USIR_AUTH_CHALLENGE_INVALID"


def test_a_restart_voids_the_puzzles(pow_: ProofOfWork, clock: FakeClock) -> None:
    answer = answer_for(pow_.issue("email", CHEAP, 60_000))
    restarted = ProofOfWork(MemoryStateStore(), lambda: clock.now_ms, run)
    assert code_of(restarted, answer) == "USIR_AUTH_CHALLENGE_INVALID"


@pytest.mark.parametrize(
    ("data", "bits"),
    [(b"\x80", 0), (b"\x01", 7), (b"\x00\x10", 11), (b"\x00\x00", 16), (b"\x7f\xff", 1)],
)
def test_leading_zero_bits(data: bytes, bits: int) -> None:
    assert leading_zero_bits(data) == bits


def test_bounds_of_the_parameters() -> None:
    for bad in ((4, 1, 1), (1024, 0, 1), (1024, 1, -1), (1024, 1, 33)):
        with pytest.raises(ValueError):
            PowParams(*bad)


def test_the_example_in_the_contract_holds() -> None:
    """contracts/http/client-auth.yaml shows one solved puzzle; the app can test against it."""
    schema = yaml.safe_load(CONTRACT.read_text(encoding="utf-8"))["components"]["schemas"]
    (example,) = schema["Challenge"]["x-usir-solved-example"]
    params = example["challenge"]["params"]
    pow_params = PowParams(params["memory_kib"], params["iterations"], params["difficulty"])
    digest = pow_hash(
        b64url_decode(example["answer"]["solution"]), b64url_decode(params["salt"]), pow_params
    )
    assert digest.hex() == example["hash_hex"]
    assert leading_zero_bits(digest) >= params["difficulty"]
    assert (
        example["password_hex"]
        == (b"usir:pow:v1" + b64url_decode(example["answer"]["solution"])).hex()
    )
