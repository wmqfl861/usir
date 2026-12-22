# SPDX-License-Identifier: AGPL-3.0-only
"""Code sessions: six digits, ten minutes, five attempts, one use."""

from __future__ import annotations

import pytest
from synapse.module_api.errors import SynapseError

from tests.auth.harness import Server, errcode, make_server
from usir_synapse.auth.codes import CODE_TTL_MS, MAX_ATTEMPTS, CodeSessions, new_code
from usir_synapse.common.testing import resolve

DIGEST = "d" * 64


@pytest.fixture
def email_server() -> Server:
    return make_server(email=True)


@pytest.fixture
def codes(email_server: Server) -> CodeSessions:
    assert email_server.auth.codes is not None
    return email_server.auth.codes


def refusal(f: object) -> tuple[str, dict[str, object]]:
    with pytest.raises(SynapseError) as raised:
        resolve(f)  # type: ignore[arg-type]
    body = raised.value.error_dict(None)
    return errcode(raised.value), {k: v for k, v in body.items() if k not in ("errcode", "error")}


def wrong(code: str) -> str:
    return f"{(int(code) + 1) % 10**6:06d}"


def test_codes_are_six_digits() -> None:
    seen = {new_code() for _ in range(200)}
    assert all(len(c) == 6 and c.isdigit() for c in seen)
    assert len(seen) > 150


def test_a_right_code_works_once(codes: CodeSessions) -> None:
    session_id, code, _ = resolve(codes.create("email", DIGEST, "INVITE"))
    session = resolve(codes.attempt(session_id, "email", code))
    assert (session.digest, session.invite_code) == (DIGEST, "INVITE")
    resolve(codes.consume(session))
    assert refusal(codes.attempt(session_id, "email", code))[0] == "USIR_AUTH_CODE_EXPIRED"
    assert refusal(codes.consume(session))[0] == "USIR_AUTH_CODE_EXPIRED"


def test_a_right_code_stays_usable_until_consumed(codes: CodeSessions) -> None:
    session_id, code, _ = resolve(codes.create("email", DIGEST, None))
    resolve(codes.attempt(session_id, "email", code))
    session = resolve(codes.attempt(session_id, "email", code))
    resolve(codes.consume(session))


def test_only_wrong_codes_count(codes: CodeSessions) -> None:
    """A right one may come again, with what the login still lacked."""
    session_id, code, _ = resolve(codes.create("email", DIGEST, None))
    for left in range(MAX_ATTEMPTS - 1, 0, -1):
        for _ in range(MAX_ATTEMPTS):
            resolve(codes.attempt(session_id, "email", code))
        assert refusal(codes.attempt(session_id, "email", wrong(code))) == (
            "USIR_AUTH_CODE_INVALID",
            {"attempts_left": left},
        )
    resolve(codes.consume(resolve(codes.attempt(session_id, "email", code))))


def test_wrong_codes_count_down_then_void_the_session(codes: CodeSessions) -> None:
    session_id, code, _ = resolve(codes.create("email", DIGEST, None))
    for left in range(MAX_ATTEMPTS - 1, -1, -1):
        assert refusal(codes.attempt(session_id, "email", wrong(code))) == (
            "USIR_AUTH_CODE_INVALID",
            {"attempts_left": left},
        )
    assert refusal(codes.attempt(session_id, "email", code))[0] == "USIR_AUTH_CODE_EXPIRED"


def test_the_right_code_after_wrong_ones(codes: CodeSessions) -> None:
    session_id, code, _ = resolve(codes.create("email", DIGEST, None))
    for _ in range(MAX_ATTEMPTS - 1):
        refusal(codes.attempt(session_id, "email", wrong(code)))
    resolve(codes.consume(resolve(codes.attempt(session_id, "email", code))))


def test_sessions_expire(email_server: Server, codes: CodeSessions) -> None:
    session_id, code, expires_ts = resolve(codes.create("email", DIGEST, None))
    assert expires_ts == email_server.api.clock.now_ms + CODE_TTL_MS
    email_server.api.clock.advance(CODE_TTL_MS)
    assert refusal(codes.attempt(session_id, "email", code))[0] == "USIR_AUTH_CODE_EXPIRED"
    assert resolve(codes.sweep()) == 1


def test_a_session_is_for_its_kind_only(codes: CodeSessions) -> None:
    session_id, code, _ = resolve(codes.create("email", DIGEST, None))
    assert refusal(codes.attempt(session_id, "phone", code))[0] == "USIR_AUTH_CODE_EXPIRED"
    resolve(codes.attempt(session_id, "email", code))


@pytest.mark.parametrize("session_id", ["unknown", "", "ü" * 10])
def test_unknown_sessions(codes: CodeSessions, session_id: str) -> None:
    assert refusal(codes.attempt(session_id, "email", "123456"))[0] == "USIR_AUTH_CODE_EXPIRED"


def test_discarded_sessions_are_gone(codes: CodeSessions) -> None:
    session_id, code, _ = resolve(codes.create("email", DIGEST, None))
    resolve(codes.discard(session_id))
    assert refusal(codes.attempt(session_id, "email", code))[0] == "USIR_AUTH_CODE_EXPIRED"


def test_the_table_holds_neither_code_nor_session_id(
    email_server: Server, codes: CodeSessions
) -> None:
    session_id, code, _ = resolve(codes.create("email", DIGEST, None))
    dump = "\n".join(email_server.api.db.conn.iterdump())
    assert session_id not in dump
    assert f"'{code}'" not in dump
