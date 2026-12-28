# SPDX-License-Identifier: AGPL-3.0-only
"""app_requests.py: what the app must never ask a server for is found in the servers' log."""

import io

import pytest

import app_requests

ROOM = "%21room%3Ahs1.usir.test"


def line(method: str, path: str, status: str = "200", agent: str = "usir") -> str:
    """A request as Synapse logs it, with the name that Docker Compose puts in front."""
    return (
        "hs1-1  | 2026-12-27 22:42:04,308 - synapse.access.http.8008 - 643 - INFO - GET-303 - 172.18.0.9 - 8008 - "
        "{@alice:hs1.usir.test} Processed request: 0.011sec/0.000sec ru=(0.006sec, 0.002sec) "
        f'db=(0.001sec/0.002sec/3) 123B {status} "{method} /_matrix/client/{path} HTTP/1.1" "{agent}" [0 dbevts]'
    )


USUAL = [
    line("GET", "v3/sync?filter=%7B%7D&set_presence=offline&timeout=30000"),
    line("PUT", f"v3/rooms/{ROOM}/send/m.room.encrypted/typing"),
    line("POST", "v3/keys/query"),
    line("GET", f"v3/rooms/{ROOM}/messages?dir=b"),
]


@pytest.fixture
def look(monkeypatch, capsys):
    """Gives the exit status, and what was printed, about a log of these lines."""

    def look(lines: list[str]) -> tuple[int, str, str]:
        monkeypatch.setattr("sys.stdin", io.StringIO("\n".join(lines)))
        status = app_requests.main()
        return status, *capsys.readouterr()

    return look


def test_the_usual_requests_pass(look):
    others = [
        "hs1-1  | 2026-12-27 22:42:04,309 - synapse.handlers.typing - 12 - INFO - PUT-1 - PUT /rooms/x/typing/y",
        line("GET", "v3/sync").replace("/_matrix/client/v3/sync", "/_synapse/admin/v1/users/x"),
        # A test that asks itself.
        line("GET", "v3/sync?timeout=0", agent="-"),
    ]
    status, out, err = look(USUAL + others)
    assert (status, err) == (0, "")
    assert out.startswith("App 的 5 个请求里没有")
    assert out.endswith("\n1 次同步都写明了“不在线”。\n")


@pytest.mark.parametrize(
    ("method", "path", "what"),
    [
        ("POST", f"v3/rooms/{ROOM}/receipt/m.read.private/%24event", "已读回执（R08-18）"),
        ("POST", f"v3/rooms/{ROOM}/read_markers", "已读到哪里（R08-18）"),
        ("PUT", f"v3/rooms/{ROOM}/typing/%40alice%3Ahs1.usir.test", "正在输入（R08-18）"),
        ("PUT", "v3/presence/%40alice%3Ahs1.usir.test/status", "在线状态（R07-18）"),
    ],
)
def test_what_the_app_never_asks_for_is_found(look, method, path, what):
    # Also when the server refused it: the app has asked.
    status, out, err = look([*USUAL, line(method, path), line(method, path, status="403")])
    assert (status, out, err) == (1, "", f"error: App 向服务器发了{what}，2 次\n")


@pytest.mark.parametrize(
    "path",
    [
        "v3/sync",
        "v3/sync?timeout=30000&since=s1_2",
        "v3/sync?set_presence=online&since=s1_2",
        "unstable/org.matrix.simplified_msc3575/sync?timeout=30000",
    ],
)
def test_a_sync_that_does_not_say_offline_says_that_the_user_is_there(look, path):
    status, out, err = look([*USUAL, line("GET", path)])
    which = f"GET /_matrix/client/{path.partition('?')[0]}"
    assert (status, out, err) == (1, "", f"error: App 向服务器发了没有写明“不在线”的同步 {which}（R07-18），1 次\n")


def test_a_log_without_requests_of_the_app_is_no_proof(look):
    listening = "hs1-1  | 2026-12-27 22:42:04,308 - synapse.app - 1 - INFO - main - Synapse now listening"
    for lines in ([listening], [listening, line("GET", "v3/sync?set_presence=offline", agent="-")]):
        status, _, err = look(lines)
        assert status == 1
        assert "没有 App 的同步" in err
