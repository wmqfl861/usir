# SPDX-License-Identifier: AGPL-3.0-only
"""What the directory said about a community, as its owner and the operators hear it."""

from __future__ import annotations

import hashlib
from typing import Any
from urllib.parse import quote

import pytest
from wp10_directory_fakes import DIRECTORY_URL, DirectoryRequest, Server, said, space_id

from usir_synapse.common.router import ADMIN_SESSION_COOKIE, AdminSession, Group
from usir_synapse.common.signing import b64url
from usir_synapse.directory.answers import PAGE
from usir_synapse.directory.listing import NAME, SETTINGS
from usir_synapse.directory.submitter import DEBOUNCE_MS, FRESH_MS

OWNER = "@ak:hs1.usir.test"
COOKIE = "session-of-an-operator"
STILL_TO_COME = (202, {"v": 1})


def refusal(reason: str | None) -> tuple[int, dict[str, Any]]:
    body = {"errcode": "USIR_DIRECTORY_REJECTED", "error": "refused"}
    return 403, body if reason is None else {**body, "reason": reason}


class Sessions:
    async def verify(self, token: str) -> AdminSession | None:
        if token == COOKIE:
            return AdminSession(session_id="0123456789abcdef", actor="ak", expires_ts=2**50)
        return None


class Asked(Server):
    """A server whose communities are all of ``OWNER``, with an operator logged in."""

    def __init__(self, *, url: str | None = DIRECTORY_URL) -> None:
        super().__init__(url=url)
        self.ctx.router.install_admin_sessions(Sessions(), owner="test")
        self.token = self.api.login("ak")

    def owned(self, seed: int, *, name: str | None = None) -> str:
        """A community that is not listed yet."""
        sid = self.community(seed, listed=False)
        settings = {"v": 1, "join_mode": "open", "owner": OWNER}
        self.set_state(sid, SETTINGS, settings, notify=False)
        if name is not None:
            self.set_state(sid, NAME, {"name": name}, notify=False)
        return sid

    def submitted(self, sid: str, *, listed: bool = True) -> None:
        self.list(sid, listed)
        self.api.advance(DEBOUNCE_MS)

    def ask(self, sid: str, token: str | None = None) -> tuple[int, dict[str, Any]]:
        path = f"/directory/communities/{quote(sid, safe='')}"
        return self.get(Group.CLIENT, path, access_token=token or self.token)

    def told(self, sid: str) -> dict[str, Any]:
        status, body = self.ask(sid)
        assert (status, body.pop("v")) == (200, 1)
        # Whom the owner has to ask about it.
        assert body.pop("directory") == "directory.usir.test"
        return body

    def removed(self, sid: str, removal: Any) -> None:
        """An operator of the directory removes the community, and tells its server."""
        _, listing = self.get(Group.PUBLIC, f"/listing/{sid}")

        def answer(request: DirectoryRequest) -> tuple[int, dict[str, Any]]:
            ask = request.body["ask"].encode()
            status, body = refusal("removed")
            if b64url(hashlib.sha256(ask).digest()) != listing["ask_sha256"]:
                return status, body
            return status, {**body, "removal": removal}

        self.directory_service.answer("/v1/submit", answer)

    def later(self, ms: int) -> None:
        """Time passes, and nothing else happens."""
        self.api.clock.advance(ms)

    def operators(self, **query: str) -> tuple[int, dict[str, Any]]:
        cookies = {ADMIN_SESSION_COOKIE: COOKIE}
        return self.get(Group.ADMIN, "/listed_communities", query=query, cookies=cookies)

    def states(self, **query: str) -> dict[str, str]:
        status, body = self.operators(**query)
        assert status == 200
        return {item["space_id"]: item["state"] for item in body["items"]}


def test_the_owner_hears_what_became_of_the_listing() -> None:
    server = Asked()
    sid = server.owned(1)
    assert server.told(sid) == {"state": "not_listed"}

    server.list(sid)
    began = server.api.clock.now_ms
    assert server.told(sid) == {"state": "waiting", "since_ts": began}
    server.api.advance(DEBOUNCE_MS)
    taken = server.api.clock.now_ms
    assert server.told(sid) == {"state": "taken", "since_ts": taken, "answered_ts": taken}

    # A change of the listing: until the directory has answered, it has the old one.
    server.set_state(sid, NAME, {"name": "改了名"})
    assert server.told(sid) == {"state": "waiting", "since_ts": taken, "answered_ts": taken}
    server.api.advance(DEBOUNCE_MS)
    again = server.api.clock.now_ms
    assert server.told(sid) == {"state": "taken", "since_ts": taken, "answered_ts": again}

    server.list(sid, listed=False)
    assert server.told(sid)["state"] == "waiting"
    server.api.advance(DEBOUNCE_MS)
    assert server.told(sid) == {"state": "not_listed"}


@pytest.mark.parametrize("reason", ["removed", "a_reason_of_tomorrow", None])
def test_the_owner_hears_why_the_directory_refused(reason: str | None) -> None:
    server = Asked()
    sid = server.owned(1)
    server.directory_service.answer("/v1/submit", refusal(reason))
    server.submitted(sid)
    first = server.api.clock.now_ms
    why = {} if reason is None else {"reason": reason}
    assert server.told(sid) == {
        "state": "refused",
        **why,
        "since_ts": first,
        "answered_ts": first,
    }
    # The same answer the next day; another reason begins anew.
    server.set_state(sid, NAME, {"name": "改了名"})
    server.api.advance(DEBOUNCE_MS)
    assert server.told(sid)["since_ts"] == first
    server.directory_service.answer("/v1/submit", refusal("card_invalid"))
    server.set_state(sid, NAME, {"name": "又改了名"})
    server.api.advance(DEBOUNCE_MS)
    now = server.told(sid)
    assert (now["reason"], now["since_ts"]) == ("card_invalid", server.api.clock.now_ms)


def test_the_owner_reads_why_the_community_was_removed() -> None:
    server = Asked()
    sid = server.owned(1, name="读书会")
    server.submitted(sid)
    taken = server.told(sid)
    assert taken["state"] == "taken"

    # The directory does not call: the owner, who cannot find the community, looks.
    removal = {"removed_ts": 5, "reason": "impersonation", "message": "请改名。\n改好了告诉我们。"}
    server.removed(sid, removal)
    server.later(FRESH_MS)
    assert server.told(sid) == taken
    server.api.advance(DEBOUNCE_MS)
    first = server.api.clock.now_ms
    refused = {"state": "refused", "reason": "removed", "since_ts": first, "answered_ts": first}
    assert server.told(sid) == {**refused, "removal": removal}
    # This server's operators can say it to an owner who asks them.
    _, body = server.operators(problems="true")
    [item] = body["items"]
    assert (item["name"], item["removal"]) == ("读书会", removal)

    # The words change: still the same removal.
    server.removed(sid, {"removed_ts": 5})
    server.later(FRESH_MS)
    server.told(sid)
    server.api.advance(DEBOUNCE_MS)
    again = server.api.clock.now_ms
    assert server.told(sid) == {**refused, "answered_ts": again, "removal": {"removed_ts": 5}}

    # The directory could not get the listing this time, so it does not know whose
    # submission it was: what it said before stands.
    server.directory_service.answer("/v1/submit", refusal("removed"))
    server.later(FRESH_MS)
    server.told(sid)
    server.api.advance(DEBOUNCE_MS)
    assert server.told(sid)["answered_ts"] == server.api.clock.now_ms
    assert server.told(sid)["removal"] == {"removed_ts": 5}

    # A change that the directory has yet to answer, and then the community is back.
    server.directory_service.answer("/v1/submit", said("taken"))
    server.set_state(sid, NAME, {"name": "读书会（北京）"})
    assert "removal" not in server.told(sid)
    server.api.advance(DEBOUNCE_MS)
    back = server.told(sid)
    assert (back["state"], back.get("removal")) == ("taken", None)
    assert server.submission(sid).removal is None


def test_a_removal_is_gone_with_the_listing() -> None:
    server = Asked()
    sid = server.owned(1)
    server.submitted(sid)
    server.removed(sid, {"removed_ts": 5, "reason": "spam"})
    server.set_state(sid, NAME, {"name": "改了名"})
    server.api.advance(DEBOUNCE_MS)
    assert server.submission(sid).removal == {"removed_ts": 5, "reason": "spam"}
    server.submitted(sid, listed=False)
    assert server.told(sid) == {"state": "not_listed"}
    assert server.submission(sid) is None


@pytest.mark.parametrize(
    ("removal", "kept"),
    [
        ({"removed_ts": 0, "new": 1}, {"removed_ts": 0}),
        ({"removed_ts": 5, "reason": "a_rule_of_tomorrow"}, None),
        ({"removed_ts": 5, "reason": "Spam!", "message": "\n"}, {"removed_ts": 5}),
        ({"removed_ts": 5, "reason": 1, "message": "改\x00名"}, {"removed_ts": 5}),
        ({"removed_ts": 5, "message": "长" * 1001}, {"removed_ts": 5}),
        ({"removed_ts": 5, "message": "长" * 1000}, None),
        ({"removed_ts": 5, "message": "\ud800"}, {"removed_ts": 5}),
    ],
)
def test_what_is_kept_of_a_removal(removal: dict[str, Any], kept: dict[str, Any] | None) -> None:
    """Only what the contract has: it ends up in the app."""
    server = Asked()
    sid = server.owned(1)
    server.submitted(sid)
    server.removed(sid, removal)
    server.later(FRESH_MS)
    server.told(sid)
    server.api.advance(DEBOUNCE_MS)
    assert server.told(sid)["removal"] == (kept or removal)


@pytest.mark.parametrize(
    "refusal_body",
    [
        {"reason": "removed", "removal": "yes"},
        {"reason": "removed", "removal": {"reason": "spam"}},
        {"reason": "removed", "removal": {"removed_ts": True}},
        {"reason": "removed", "removal": {"removed_ts": -1}},
        {"reason": "removed", "removal": {"removed_ts": 2**53}},
        {"reason": "card_invalid", "removal": {"removed_ts": 5}},
    ],
)
def test_what_is_no_removal(refusal_body: dict[str, Any]) -> None:
    server = Asked()
    sid = server.owned(1)
    body = {"errcode": "USIR_DIRECTORY_REJECTED", "error": "refused", **refusal_body}
    server.directory_service.answer("/v1/submit", (403, body))
    server.submitted(sid)
    told = server.told(sid)
    assert (told["reason"], told.get("removal")) == (refusal_body["reason"], None)


def test_a_directory_that_does_not_answer_and_a_server_it_cannot_reach() -> None:
    server = Asked()
    sid = server.owned(1)
    server.directory_service.answer("/v1/submit", ConnectionRefusedError())
    server.list(sid)
    began = server.api.clock.now_ms
    server.api.advance(DEBOUNCE_MS)
    assert server.told(sid) == {"state": "no_answer", "since_ts": began}

    server.directory_service.answer("/v1/submit", said("unreachable"))
    server.api.clock.advance(10 * 60_000)
    server.tick()
    now = server.api.clock.now_ms
    assert server.told(sid) == {"state": "unreachable", "since_ts": now, "answered_ts": now}

    server.directory_service.answer("/v1/submit", said("taken"))
    server.api.clock.advance(10 * 60_000)
    server.tick()
    taken = server.api.clock.now_ms
    # A day on which the directory is away does not take back what it said.
    server.directory_service.answer("/v1/submit", ConnectionRefusedError())
    server.api.clock.advance(26 * 60 * 60_000)
    server.tick()
    assert server.submission(sid).failures == 1
    assert server.told(sid) == {"state": "taken", "since_ts": taken, "answered_ts": taken}


def test_a_delisted_community_that_the_search_may_still_find() -> None:
    server = Asked()
    sid = server.owned(1)
    server.submitted(sid)
    server.directory_service.answer("/v1/submit", said("unreachable"))
    server.submitted(sid, listed=False)
    assert server.told(sid)["state"] == "unreachable"
    assert server.states() == {sid: "unreachable"}


def test_only_the_owner_may_ask() -> None:
    """Everybody else gets one and the same answer, whatever the room is."""
    server = Asked()
    sid = server.owned(1)
    server.submitted(sid)
    other = server.api.login("bo")
    unknown = space_id(99)
    answers = [server.ask(sid, other), server.ask(unknown), server.ask(unknown, other)]
    assert [status for status, _ in answers] == [403] * 3
    assert answers[0] == answers[1] == answers[2]
    assert server.get(Group.CLIENT, f"/directory/communities/{sid}")[0] == 401
    # The owner of a community that was closed is none any more.
    server.local.discard(sid)
    assert server.ask(sid)[0] == 403


def test_operators_see_every_listed_community() -> None:
    server = Asked()
    fine, away, refused, hidden = (server.owned(n, name=f"社群 {n}") for n in range(4))
    server.submitted(fine)
    server.directory_service.answer("/v1/submit", said("unreachable"))
    server.submitted(away)
    server.directory_service.answer("/v1/submit", refusal("removed"))
    server.submitted(refused)
    now = server.api.clock.now_ms

    status, body = server.operators()
    assert (status, body["directory"]) == (200, "directory.usir.test")
    assert "next_cursor" not in body
    assert [item["space_id"] for item in body["items"]] == sorted([fine, away, refused])
    [item] = [item for item in body["items"] if item["space_id"] == refused]
    assert item == {
        "space_id": refused,
        "name": "社群 2",
        "state": "refused",
        "reason": "removed",
        "since_ts": now,
        "answered_ts": now,
        "next_ts": server.submission(refused).due_ts,
    }
    assert server.states(problems="false") == server.states()
    assert server.states(problems="true") == {away: "unreachable", refused: "refused"}

    # A change that the directory has not heard of is no problem, one that it does not
    # answer to is.
    server.directory_service.answer("/v1/submit", ConnectionRefusedError())
    server.set_state(refused, NAME, {"name": "改了名"})
    server.set_state(fine, NAME, {"name": "也改了名"})
    assert server.states(problems="true") == {away: "unreachable"}
    server.api.advance(DEBOUNCE_MS)
    assert server.states(problems="true") == {
        fine: "no_answer",
        away: "unreachable",
        refused: "no_answer",
    }
    assert hidden not in server.states()


def test_operators_page_through_the_communities() -> None:
    server = Asked()
    ids = sorted(server.owned(n) for n in range(PAGE + 3))
    for sid in ids:
        server.list(sid)
    # One in the first page is neither listed nor known to the directory: it is left out.
    server.list(ids[7], listed=False)
    _, first = server.operators()
    assert [item["space_id"] for item in first["items"]] == ids[:7] + ids[8:PAGE]
    assert first["next_cursor"] == ids[PAGE - 1]
    _, last = server.operators(cursor=first["next_cursor"])
    assert [item["space_id"] for item in last["items"]] == ids[PAGE:]
    assert "next_cursor" not in last
    assert server.operators(cursor="' OR 1=1")[0] == 400
    assert server.operators(problems="1")[0] == 400


def test_names_come_without_nul() -> None:
    server = Asked()
    sid = server.owned(1, name="桌\x00游")
    server.list(sid)
    _, body = server.operators()
    assert [item["name"] for item in body["items"]] == ["桌\ufffd游"]


def test_a_server_without_a_directory() -> None:
    server = Asked(url=None)
    sid = server.owned(1)
    status, body = server.ask(sid)
    assert (status, body["errcode"]) == (503, "USIR_DIRECTORY_UNAVAILABLE")
    assert server.operators() == (200, {"v": 1, "items": []})
