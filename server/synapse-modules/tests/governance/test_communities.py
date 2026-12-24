# SPDX-License-Identifier: AGPL-3.0-only
"""Closing a community through the admin API (AC12): only this server's communities, and in
two steps: frozen first, dissolved when the days are over."""

from __future__ import annotations

import copy
import json
from collections.abc import Callable
from dataclasses import dataclass, field
from typing import Any
from urllib.parse import quote

import pytest
from synapse.api.errors import SynapseError
from synapse.util.frozenutils import freeze

from tests.restores import after_restore
from usir_synapse import UsirModule
from usir_synapse.common import constants
from usir_synapse.common.rooms import RoomClass, RoomKind
from usir_synapse.common.router import ADMIN_SESSION_COOKIE, AdminSession, Group
from usir_synapse.common.testing import FakeAdminApi, FakeModuleApi, FakeRequest, resolve
from usir_synapse.common.tunables import TunableError
from usir_synapse.governance import Governance
from usir_synapse.governance.communities import (
    CLOSURE_DAYS,
    DAY_MS,
    DISSOLVED,
    FROZEN,
    NAME,
    PAGE_SIZE,
    SETTINGS,
    TASK,
    TASK_INTERVAL_MS,
)
from usir_synapse.governance.guard import CREATE

HERE = "hs1.usir.test"
COOKIE = "session-of-ak"
SPACE = "!" + "s" * 43
OTHER_SPACE = "!" + "t" * 43
CHANNEL = "!" + "c" * 43
DM = "!" + "d" * 43
FOREIGN_SPACE = "!" + "f" * 43
FOREIGN_ROOM = "!" + "g" * 43
UNKNOWN = "!" + "u" * 43
SERVICE_HERE = f"@usir:{HERE}"
SERVICE_THERE = "@usir:hs2.usir.test"
OWNER = f"@u{'o' * 16}:{HERE}"
MEMBER = f"@u{'m' * 16}:{HERE}"
#: What an operator tells the owner.
TOLD = {"reason": "spam", "message": "全是广告。\n要申诉就写信来"}


@dataclass
class Event:
    sender: str
    content: Any = field(default_factory=dict)
    origin_server_ts: int = 0


class Api(FakeModuleApi):
    """The rooms this server has: the state this package reads."""

    def __init__(self) -> None:
        super().__init__()
        self.state: dict[str, dict[tuple[str, str], Event]] = {
            CHANNEL: {(CREATE, ""): Event(SERVICE_HERE)},
            DM: {(CREATE, ""): Event(f"@u{'a' * 16}:{HERE}")},
            # Synapse freezes event content: an immutable mapping, not a dict.
            FOREIGN_SPACE: {(CREATE, ""): Event(SERVICE_THERE, freeze({"type": "m.space"}))},
            FOREIGN_ROOM: {(CREATE, ""): Event(SERVICE_THERE)},
        }
        self.add_community(SPACE, "Night owls")
        self.put(SPACE, SETTINGS, {"v": 1, "owner": OWNER})
        self.add_community(OTHER_SPACE)

    def add_community(self, space_id: str, name: str | None = None) -> None:
        self.state[space_id] = {(CREATE, ""): Event(SERVICE_HERE, {"type": "m.space"})}
        if name is not None:
            self.put(space_id, NAME, {"name": name})

    def put(self, space_id: str, event_type: str, content: dict[str, Any]) -> None:
        event = Event(SERVICE_HERE, freeze(content), self.clock.now_ms)
        self.state[space_id][event_type, ""] = event

    async def get_room_state(self, room_id: str, event_filter: Any = None) -> dict[Any, Any]:
        state = self.state.get(room_id, {})
        return {key: event for key, event in state.items() if key in event_filter}


class Sessions:
    async def verify(self, token: str) -> AdminSession | None:
        if token == COOKIE:
            return AdminSession(session_id="s1", actor="ak", expires_ts=2**50)
        return None


class Communities:
    """WP2, as far as this package has to do with it."""

    def __init__(self, api: Api) -> None:
        self.api = api
        #: Its part has not started: it knows no community, and does nothing.
        self.away = False
        self.error: Exception | None = None
        #: After a restore: what the other servers in there still have of a space. Not until
        #: they answered.
        self.elsewhere: dict[str, dict[tuple[str, str], Event]] = {}
        self.asking = False

    async def classify(self, room_id: str) -> RoomClass | None:
        # Only the rooms of this server's communities.
        if room_id == CHANNEL:
            return RoomClass(RoomKind.CHAT, space_id=SPACE, channel_key="general")
        create = self.api.state.get(room_id, {}).get((CREATE, ""))
        if self.away or create is None or create.sender != SERVICE_HERE:
            return None
        return RoomClass(RoomKind.SPACE, space_id=room_id)

    async def freeze(self, space_id: str, dissolves_ts: int) -> None:
        content = {"v": 1, "frozen": True, "dissolves_ts": dissolves_ts}
        self._mark(space_id, FROZEN, content)

    async def unfreeze(self, space_id: str) -> None:
        if self.frozen(space_id) is not None:
            self._mark(space_id, FROZEN, {"v": 1, "frozen": False})

    async def dissolve(self, space_id: str) -> None:
        self._mark(space_id, DISSOLVED, {"v": 1})

    async def recover(self, space_id: str) -> None:
        if self.asking:
            raise TimeoutError
        if space_id in self.elsewhere:
            self.api.state[space_id] = self.elsewhere.pop(space_id)

    def _mark(self, space_id: str, event_type: str, content: dict[str, Any]) -> None:
        if self.error is not None:
            raise self.error
        if not self.away and space_id in self.api.state and not self.dissolved(space_id):
            self.api.put(space_id, event_type, content)

    def frozen(self, space_id: str) -> int | None:
        """Until when, if it is."""
        event = self.api.state.get(space_id, {}).get((FROZEN, ""))
        return None if event is None else event.content.get("dissolves_ts")

    def dissolved(self, space_id: str) -> bool:
        return (DISSOLVED, "") in self.api.state.get(space_id, {})


class Admin:
    def __init__(self) -> None:
        self.api = Api()
        self.module = UsirModule(  # type: ignore[arg-type]
            UsirModule.parse_config({"subpackages": ["governance"]}),
            self.api,
            http=FakeAdminApi(self.api),
        )
        ctx = self.module.ctx
        ctx.router.install_admin_sessions(Sessions(), owner="test")
        self.wp2 = Communities(self.api)
        ctx.rooms.register("test", self.wp2.classify)
        ctx.hooks.freeze_community.register("test", self.wp2.freeze)
        ctx.hooks.unfreeze_community.register("test", self.wp2.unfreeze)
        ctx.hooks.close_community.register("test", self.wp2.dissolve)
        ctx.hooks.recover_community.register("test", self.wp2.recover)
        assert resolve(self.module.started)

    @property
    def governance(self) -> Governance:
        part = self.module.part("governance")
        assert isinstance(part, Governance)
        return part

    @property
    def now(self) -> int:
        return self.api.clock.now_ms

    def request(
        self,
        method: str,
        path: str,
        body: dict[str, Any] | None = None,
        *,
        query: dict[str, str] | None = None,
        cookie: str | None = COOKIE,
    ) -> tuple[int, dict[str, Any]]:
        request = FakeRequest(
            method,
            constants.HTTP_ADMIN_V1 + path,
            json_body=body,
            query=query,
            headers={"Content-Type": "application/json"} if body is not None else None,
            cookies={ADMIN_SESSION_COOKIE: cookie} if cookie is not None else None,
        )
        try:
            return resolve(self.module.ctx.router.dispatch(Group.ADMIN, request))  # type: ignore[arg-type]
        except SynapseError as e:
            return e.code, e.error_dict(None)

    def close(
        self, space_id: str, note: str | None = None, told: Any = None
    ) -> tuple[int, dict[str, Any]]:
        body: dict[str, Any] = {"v": 1}
        body |= {} if note is None else {"note": note}
        body |= {} if told is None else {"told": told}
        return self.request("POST", f"/communities/{quote(space_id, safe='')}/closure", body)

    def write(self, space_id: str, **words: Any) -> tuple[int, dict[str, Any]]:
        path = f"/communities/{quote(space_id, safe='')}/closure"
        return self.request("PUT", path, {"v": 1, **words})

    def asks(self, user_id: str, space_id: str = SPACE) -> tuple[int, dict[str, Any]]:
        """What the server tells one of its accounts about the closing of a community."""
        path = f"{constants.HTTP_CLIENT_V1}/communities/{quote(space_id, safe='')}/closure"
        token = self.api.login(user_id[1:].split(":")[0])
        request = FakeRequest("GET", path, access_token=token)
        try:
            return resolve(self.module.ctx.router.dispatch(Group.CLIENT, request))  # type: ignore[arg-type]
        except SynapseError as e:
            return e.code, e.error_dict(None)

    def reopen(self, space_id: str) -> tuple[int, dict[str, Any]]:
        return self.request("DELETE", f"/communities/{quote(space_id, safe='')}/closure")

    def closing(self) -> list[dict[str, Any]]:
        """All pages of the list."""
        items: list[dict[str, Any]] = []
        query: dict[str, str] | None = None
        while True:
            status, body = self.request("GET", "/closing_communities", query=query)
            assert status == 200
            items += body["items"]
            if "next_cursor" not in body:
                return items
            query = {"cursor": body["next_cursor"]}

    def rows(self) -> list[tuple[str, str]]:
        """What this package still means to do."""
        sql = "SELECT space_id, state FROM usir_governance_closures ORDER BY space_id"
        return [(space_id, state) for space_id, state in self.api.db.query(sql)]

    def round_after(self, ms: int = TASK_INTERVAL_MS) -> None:
        """The next round of the task, when that much time has passed."""
        self.api.advance(ms)
        self.api.run_looping_call(f"usir_{TASK}")

    def back_up(self) -> Callable[[], dict[str, dict[tuple[str, str], Event]]]:
        """Returns what goes back to how it is now, as a restore does. That returns what the
        spaces say by then, which other servers in them still have."""
        rows = self.api.db.query("SELECT * FROM usir_governance_closures")
        then = copy.deepcopy(self.api.state)

        def bring_back() -> dict[str, dict[tuple[str, str], Event]]:
            self.api.db.query("DELETE FROM usir_governance_closures")
            for row in rows:
                places = ", ".join("?" * len(row))
                insert = f"INSERT INTO usir_governance_closures VALUES ({places})"  # noqa: S608
                self.api.db.query(insert, row)
            after_restore(self.api.db, "usir_governance_closures", self.now)
            since, self.api.state = self.api.state, copy.deepcopy(then)
            return since

        return bring_back

    def actions(self) -> list[tuple[str, str, str, str | None]]:
        rows = resolve(self.governance.log.recent())
        return [(a.actor, a.action, a.target, a.note) for a in reversed(rows)]


@pytest.fixture
def admin() -> Admin:
    return Admin()


# ---- What can be closed ----


def test_closing_a_community_freezes_it_and_leaves_it_there(admin: Admin) -> None:
    closed_ts, dissolves_ts = admin.now, admin.now + 7 * DAY_MS
    community = {
        "space_id": SPACE,
        "name": "Night owls",
        "note": "illegal content",
        "closed_ts": closed_ts,
        "dissolves_ts": dissolves_ts,
    }
    assert admin.close(SPACE, "illegal content") == (200, {"v": 1, "community": community})
    assert admin.wp2.frozen(SPACE) == dissolves_ts and not admin.wp2.dissolved(SPACE)
    assert admin.closing() == [community]
    assert admin.actions() == [("ak", "community.close", SPACE, "illegal content")]


def test_a_community_without_a_name_and_a_note(admin: Admin) -> None:
    status, body = admin.close(OTHER_SPACE)
    assert status == 200
    assert set(body["community"]) == {"space_id", "closed_ts", "dissolves_ts"}
    assert admin.closing() == [body["community"]]


def test_a_community_of_another_server_can_only_be_blocked(admin: Admin) -> None:
    st, res = admin.close(FOREIGN_SPACE)
    assert (st, res["errcode"]) == (409, "USIR_GOVERNANCE_NOT_LOCAL")
    assert admin.rows() == [] and admin.actions() == []


@pytest.mark.parametrize("room_id", [CHANNEL, DM, FOREIGN_ROOM, UNKNOWN])
def test_rooms_that_are_not_a_community_are_not_found(admin: Admin, room_id: str) -> None:
    st, res = admin.close(room_id)
    assert (st, res["errcode"]) == (404, "USIR_COMMUNITY_NOT_FOUND")
    assert admin.rows() == [] and admin.actions() == []


@pytest.mark.parametrize("space_id", ["no-bang", "!", "!" + "a" * 255, "!bad id"])
def test_malformed_space_ids_are_refused(admin: Admin, space_id: str) -> None:
    for st, res in (admin.close(space_id), admin.write(space_id), admin.reopen(space_id)):
        assert (st, res["errcode"]) == (400, "M_INVALID_PARAM")
    assert admin.rows() == []


def test_closing_needs_the_admin_session(admin: Admin) -> None:
    closure = f"/communities/{quote(SPACE, safe='')}/closure"
    for method, path, body in (
        ("POST", closure, {"v": 1}),
        ("PUT", closure, {"v": 1}),
        ("DELETE", closure, None),
        ("GET", "/closing_communities", None),
    ):
        st, res = admin.request(method, path, body, cookie=None)
        assert (st, res["errcode"]) == (401, "USIR_ADMIN_SESSION_REQUIRED")
    assert admin.rows() == []


# ---- While it is being closed ----


def test_closing_it_again_only_changes_the_note(admin: Admin) -> None:
    dissolves_ts = admin.close(SPACE, "illegal content")[1]["community"]["dissolves_ts"]
    admin.api.advance(DAY_MS)
    status, body = admin.close(SPACE, "asked by a court")
    assert status == 200
    assert body["community"]["dissolves_ts"] == dissolves_ts == admin.wp2.frozen(SPACE)
    assert body["community"]["note"] == "asked by a court"
    assert admin.closing() == [body["community"]]
    assert [action[1:] for action in admin.actions()] == [
        ("community.close", SPACE, "illegal content"),
        ("community.note", SPACE, "asked by a court"),
    ]


def test_what_is_written_about_it_changes_and_nothing_else(admin: Admin) -> None:
    community = admin.close(SPACE, "for us", TOLD)[1]["community"]
    frozen = admin.wp2.frozen(SPACE)
    admin.api.advance(DAY_MS)
    # Even when WP2 could do nothing now.
    admin.wp2.error = RuntimeError("not now")
    for words in ({"note": "asked by a court", "told": TOLD}, {"told": {"reason": "scam"}}, {}):
        kept = {key: community[key] for key in ("space_id", "name", "closed_ts", "dissolves_ts")}
        assert admin.write(SPACE, **words) == (200, {"v": 1, "community": {**kept, **words}})
        assert admin.closing() == [{**kept, **words}]
    assert admin.wp2.frozen(SPACE) == frozen
    assert [action[1:] for action in admin.actions()] == [
        ("community.close", SPACE, "for us"),
        ("community.tell", SPACE, json.dumps(TOLD, ensure_ascii=False)),
        ("community.note", SPACE, "asked by a court"),
        ("community.note", SPACE, None),
        ("community.tell", SPACE, '{"reason": "scam"}'),
        ("community.tell", SPACE, "{}"),
    ]


def test_writing_about_it_never_closes_it(admin: Admin) -> None:
    def nothing(space_id: str) -> bool:
        status, body = admin.write(space_id, note="late", told=TOLD)
        return (status, body["errcode"]) == (404, "M_NOT_FOUND")

    assert nothing(SPACE) and nothing(CHANNEL) and nothing(UNKNOWN)
    # Another operator was faster and gave it back.
    admin.close(SPACE)
    admin.reopen(SPACE)
    assert nothing(SPACE) and admin.rows() == [] and admin.wp2.frozen(SPACE) is None
    # Not even while that has not worked yet.
    admin.close(SPACE)
    admin.wp2.error = RuntimeError("not now")
    admin.reopen(SPACE)
    assert nothing(SPACE) and admin.rows() == [(SPACE, "reopening")]
    # And once it is being dissolved, it is too late.
    admin.close(SPACE)
    admin.round_after(7 * DAY_MS)
    assert nothing(SPACE) and admin.rows() == [(SPACE, "dissolving")]
    assert {action[1] for action in admin.actions()} == {"community.close", "community.reopen"}


# ---- What its owner is told ----


def test_the_owner_learns_why_it_is_being_closed(admin: Admin) -> None:
    times = {"closed_ts": admin.now, "dissolves_ts": admin.now + 7 * DAY_MS}
    status, body = admin.close(SPACE, "seen in report r_1, reported by Bob", TOLD)
    assert status == 200 and body["community"]["told"] == TOLD
    assert admin.closing() == [body["community"]]
    admin.api.advance(DAY_MS)
    # And not the note.
    assert admin.asks(OWNER) == (200, {"v": 1, "closure": {**times, **TOLD}})
    actions = admin.actions()
    assert [action[1:3] for action in actions] == [
        ("community.close", SPACE),
        ("community.tell", SPACE),
    ]
    assert json.loads(actions[1][3] or "") == TOLD


def test_an_operator_may_say_nothing(admin: Admin) -> None:
    times = {"closed_ts": admin.now, "dissolves_ts": admin.now + 7 * DAY_MS}
    for told in (None, {}, {"reason": None, "message": None}):
        assert "told" not in admin.close(SPACE, "for us", told)[1]["community"]
        assert admin.asks(OWNER) == (200, {"v": 1, "closure": times})
    assert admin.actions() == [("ak", "community.close", SPACE, "for us")]


def test_what_the_owner_is_told_can_be_changed(admin: Admin) -> None:
    admin.close(SPACE, "for us", TOLD)
    times = {"closed_ts": admin.now, "dissolves_ts": admin.now + 7 * DAY_MS}
    admin.api.advance(DAY_MS)
    corrected = {**TOLD, "reason": "scam"}
    for told in (corrected, corrected, None):
        status, body = admin.close(SPACE, "for us", told)
        assert status == 200 and body["community"].get("told") == told
        assert admin.asks(OWNER) == (200, {"v": 1, "closure": {**times, **(told or {})}})
    # What is as before is not an action.
    actions = admin.actions()
    assert [action[1] for action in actions] == ["community.close"] + ["community.tell"] * 3
    assert [json.loads(action[3] or "") for action in actions[1:]] == [TOLD, corrected, {}]


@pytest.mark.parametrize("told", ["spam", {"reason": "Not a reason"}, {"message": " \n"}])
def test_malformed_words_close_nothing(admin: Admin, told: Any) -> None:
    status, body = admin.close(SPACE, None, told)
    assert (status, body["errcode"]) == (400, "M_INVALID_PARAM")
    assert admin.rows() == [] and admin.wp2.frozen(SPACE) is None
    admin.close(SPACE, None, TOLD)
    assert admin.write(SPACE, told=told)[1]["errcode"] == "M_INVALID_PARAM"
    assert admin.closing()[0]["told"] == TOLD


def test_nobody_else_is_told(admin: Admin, caplog: pytest.LogCaptureFixture) -> None:
    caplog.set_level("DEBUG")
    admin.close(SPACE, None, TOLD)
    nothing = admin.asks(MEMBER)
    assert (nothing[0], nothing[1]["errcode"]) == (404, "M_NOT_FOUND")
    # The same for one that nobody closes, for one without settings, and for no community.
    for user_id, space_id in ((OWNER, OTHER_SPACE), (OWNER, UNKNOWN), (OWNER, CHANNEL)):
        assert admin.asks(user_id, space_id) == nothing
    admin.close(OTHER_SPACE, None, TOLD)
    assert admin.asks(OWNER, OTHER_SPACE) == nothing
    assert admin.asks(OWNER, "!bad id")[0] == 400
    assert "全是广告" not in caplog.text


def test_nothing_of_a_closing_that_was_taken_back_comes_back(admin: Admin) -> None:
    admin.close(SPACE, None, TOLD)
    admin.wp2.error = RuntimeError("not now")
    admin.reopen(SPACE)
    # It is still frozen, but the operator has decided.
    assert admin.asks(OWNER)[0] == 404
    admin.wp2.error = None
    admin.round_after()
    assert admin.asks(OWNER)[0] == 404
    assert "told" not in admin.close(SPACE)[1]["community"]
    assert not TOLD.keys() & admin.asks(OWNER)[1]["closure"].keys()


def test_the_owner_can_ask_until_it_is_dissolved(admin: Admin) -> None:
    admin.close(SPACE, None, TOLD)
    admin.wp2.error = RuntimeError("not now")
    admin.round_after(7 * DAY_MS)
    assert admin.rows() == [(SPACE, "dissolving")]
    assert admin.asks(OWNER)[1]["closure"].items() >= TOLD.items()
    admin.wp2.error = None
    admin.round_after()
    assert admin.wp2.dissolved(SPACE) and admin.asks(OWNER)[0] == 404


# ---- Taking it back ----


def test_the_community_is_given_back(admin: Admin) -> None:
    admin.close(SPACE)
    admin.api.advance(7 * DAY_MS - 1)
    assert admin.reopen(SPACE) == (200, {"v": 1})
    assert admin.wp2.frozen(SPACE) is None
    assert admin.closing() == [] and admin.rows() == []
    assert admin.actions()[-1] == ("ak", "community.reopen", SPACE, None)
    # And nothing comes after it.
    admin.round_after(DAY_MS)
    assert admin.wp2.frozen(SPACE) is None and not admin.wp2.dissolved(SPACE)
    st, res = admin.reopen(SPACE)
    assert (st, res["errcode"]) == (404, "M_NOT_FOUND")


def test_the_next_to_be_dissolved_come_first(admin: Admin) -> None:
    resolve(admin.module.ctx.tunables.update({CLOSURE_DAYS: 30}))
    admin.close(SPACE)
    admin.api.advance(DAY_MS)
    # A new number of days is for those closed from now on.
    resolve(admin.module.ctx.tunables.update({CLOSURE_DAYS: 3}))
    admin.close(OTHER_SPACE)
    first, second = admin.closing()
    assert (first["space_id"], first["dissolves_ts"]) == (OTHER_SPACE, admin.now + 3 * DAY_MS)
    assert (second["space_id"], second["dissolves_ts"]) == (SPACE, admin.now + 29 * DAY_MS)


@pytest.mark.parametrize("days", [2, 91])
def test_the_operators_always_have_some_days_to_take_it_back(admin: Admin, days: int) -> None:
    with pytest.raises(TunableError):
        resolve(admin.module.ctx.tunables.update({CLOSURE_DAYS: days}))


def test_the_list_comes_in_pages(admin: Admin) -> None:
    spaces = [f"!{n:043}" for n in range(2 * PAGE_SIZE + 1)]
    for n, space_id in enumerate(spaces):
        admin.api.add_community(space_id)
        admin.close(space_id)
        if n % 3 == 0:  # some were closed at the same moment
            admin.api.clock.advance(1)
    status, page = admin.request("GET", "/closing_communities")
    assert status == 200 and len(page["items"]) == PAGE_SIZE
    assert [item["space_id"] for item in admin.closing()] == spaces


@pytest.mark.parametrize("cursor", ["%%%", "x" * 401, "MTIz", "YWJjfCFy"])
def test_a_bad_cursor_is_refused(admin: Admin, cursor: str) -> None:
    status, body = admin.request("GET", "/closing_communities", query={"cursor": cursor})
    assert (status, body["errcode"]) == (400, "M_INVALID_PARAM")


# ---- When the days are over ----


def test_the_community_is_dissolved_when_its_days_are_over(admin: Admin) -> None:
    admin.close(SPACE)
    admin.close(OTHER_SPACE)
    admin.reopen(OTHER_SPACE)
    admin.round_after(7 * DAY_MS - TASK_INTERVAL_MS)
    assert not admin.wp2.dissolved(SPACE)
    admin.round_after()
    assert admin.wp2.dissolved(SPACE) and not admin.wp2.dissolved(OTHER_SPACE)
    assert admin.closing() == [] and admin.rows() == []


def test_nobody_takes_it_back_any_more_once_its_time_has_come(admin: Admin) -> None:
    admin.close(SPACE)
    admin.api.clock.advance(7 * DAY_MS)  # and no round yet
    st, res = admin.reopen(SPACE)
    assert (st, res["errcode"]) == (404, "M_NOT_FOUND")
    admin.round_after()
    assert admin.wp2.dissolved(SPACE)


def test_its_owner_can_be_faster(admin: Admin) -> None:
    """The owner dissolves it while it is being closed: there is nothing left to do."""
    for space_id in (SPACE, OTHER_SPACE):
        admin.close(space_id)
        resolve(admin.wp2.dissolve(space_id))
    st, res = admin.reopen(SPACE)
    assert (st, res["errcode"]) == (410, "USIR_COMMUNITY_DISSOLVED")
    assert admin.rows() == [(OTHER_SPACE, "closing")]
    admin.round_after()
    assert admin.rows() == []
    logged = [action[1] for action in admin.actions()]
    assert logged == ["community.close"] * 2 + ["community.reopen"]


def test_a_dissolved_community_is_not_closed(admin: Admin) -> None:
    resolve(admin.wp2.dissolve(SPACE))
    st, res = admin.close(SPACE)
    assert (st, res["errcode"]) == (410, "USIR_COMMUNITY_DISSOLVED")
    assert admin.rows() == [] and admin.actions() == []


def test_a_community_whose_space_is_deleted_is_forgotten(admin: Admin) -> None:
    admin.close(SPACE)
    del admin.api.state[SPACE]
    admin.round_after()
    assert admin.rows() == []


# ---- What did not work is made up for ----


def fail(admin: Admin) -> None:
    admin.wp2.error = RuntimeError("the marker could not be sent")


def be_away(admin: Admin) -> None:
    admin.wp2.away = True


@pytest.mark.parametrize("trouble", [fail, be_away])
def test_what_an_operator_decided_is_done_as_soon_as_it_can_be(
    admin: Admin, trouble: Callable[[Admin], None]
) -> None:
    def works_again() -> None:
        admin.wp2.error, admin.wp2.away = None, False
        admin.round_after()

    # It can still be taken back when freezing it does not work: 200, and it is listed.
    admin.wp2.error = RuntimeError("the marker could not be sent")
    status, body = admin.close(SPACE, "illegal content")
    assert (status, admin.closing()) == (200, [body["community"]])
    trouble(admin)
    admin.round_after()
    assert admin.wp2.frozen(SPACE) is None
    works_again()
    assert admin.wp2.frozen(SPACE) == body["community"]["dissolves_ts"]

    trouble(admin)
    assert admin.reopen(SPACE) == (200, {"v": 1})
    admin.round_after()
    assert admin.wp2.frozen(SPACE) is not None and admin.rows() == [(SPACE, "reopening")]
    assert admin.closing() == []
    works_again()
    assert admin.wp2.frozen(SPACE) is None and admin.rows() == []

    admin.close(SPACE)
    trouble(admin)
    admin.round_after(7 * DAY_MS)
    assert not admin.wp2.dissolved(SPACE) and admin.rows() == [(SPACE, "dissolving")]
    assert admin.closing() == []
    works_again()
    assert admin.wp2.dissolved(SPACE) and admin.rows() == []


def test_it_can_be_closed_again_before_it_was_given_back(admin: Admin) -> None:
    admin.close(SPACE, "illegal content")
    fail(admin)
    admin.reopen(SPACE)
    admin.api.advance(DAY_MS)
    admin.wp2.error = None
    status, body = admin.close(SPACE)
    # Closed anew: with all its days, and its own note.
    assert status == 200 and "note" not in body["community"]
    assert body["community"]["dissolves_ts"] == admin.now + 7 * DAY_MS == admin.wp2.frozen(SPACE)
    assert admin.rows() == [(SPACE, "closing")]
    assert [action[1] for action in admin.actions()] == [
        "community.close",
        "community.reopen",
        "community.close",
    ]


def test_one_community_that_fails_does_not_hold_up_the_others(admin: Admin) -> None:
    admin.close(SPACE)
    admin.close(OTHER_SPACE)
    dissolve = admin.wp2.dissolve

    async def broken(space_id: str) -> None:
        if space_id == SPACE:
            raise RuntimeError("the marker could not be sent")
        await dissolve(space_id)

    admin.module.ctx.hooks.close_community._handlers[:] = [("test", broken)]
    admin.round_after(7 * DAY_MS)
    assert admin.wp2.dissolved(OTHER_SPACE) and not admin.wp2.dissolved(SPACE)
    assert admin.rows() == [(SPACE, "dissolving")]


# ---- After a restore of the server ----


def test_after_a_restore_its_days_count_anew(admin: Admin) -> None:
    """The closing was taken back since the backup. Nobody else is in there who knows that,
    and its time is over by now."""
    admin.close(SPACE, "illegal content")
    bring_back = admin.back_up()
    admin.api.advance(DAY_MS)
    admin.reopen(SPACE)
    admin.api.clock.advance(7 * DAY_MS)
    bring_back()
    [community] = admin.closing()
    assert community["note"] == "illegal content"
    assert community["dissolves_ts"] == admin.now + 7 * DAY_MS
    admin.round_after()
    assert admin.wp2.frozen(SPACE) == community["dissolves_ts"]
    assert not admin.wp2.dissolved(SPACE)
    assert admin.reopen(SPACE) == (200, {"v": 1})
    admin.round_after(7 * DAY_MS)
    assert admin.wp2.frozen(SPACE) is None and not admin.wp2.dissolved(SPACE)


def test_a_closing_is_over_if_another_server_knows_that_it_was_taken_back(admin: Admin) -> None:
    for space_id in (SPACE, OTHER_SPACE):
        admin.close(space_id)
    bring_back = admin.back_up()
    admin.api.advance(DAY_MS)
    admin.reopen(SPACE)
    taken_back = admin.now
    admin.api.clock.advance(7 * DAY_MS)
    admin.wp2.elsewhere = bring_back()
    # While the others are being asked nothing happens.
    admin.wp2.asking = True
    before = admin.wp2.frozen(SPACE)
    admin.round_after()
    assert admin.wp2.frozen(SPACE) == before and len(admin.rows()) == 2
    admin.wp2.asking = False
    admin.round_after()
    assert admin.rows() == [(OTHER_SPACE, "closing")]
    # Nothing was written into the space.
    marker = admin.api.state[SPACE][FROZEN, ""]
    assert (marker.content["frozen"], marker.origin_server_ts) == (False, taken_back)
    # The other one is still closing, with new days.
    [community] = admin.closing()
    assert admin.wp2.frozen(OTHER_SPACE) == community["dissolves_ts"] > admin.now + 6 * DAY_MS
    admin.round_after(7 * DAY_MS)
    assert admin.wp2.dissolved(OTHER_SPACE) and not admin.wp2.dissolved(SPACE)


def test_an_operator_can_close_it_once_more_after_a_restore(admin: Admin) -> None:
    admin.close(SPACE)
    bring_back = admin.back_up()
    admin.api.advance(DAY_MS)
    admin.reopen(SPACE)
    admin.wp2.elsewhere = bring_back()
    resolve(admin.wp2.recover(SPACE))  # and no round yet
    status, body = admin.close(SPACE, "asked by a court")
    assert status == 200
    admin.round_after()
    assert admin.closing() == [body["community"]]
    assert admin.wp2.frozen(SPACE) == body["community"]["dissolves_ts"]


def test_that_an_earlier_closing_was_taken_back_says_nothing_of_this_one(admin: Admin) -> None:
    admin.close(SPACE)
    admin.reopen(SPACE)
    fail(admin)
    admin.close(SPACE)
    admin.wp2.error = None
    assert admin.wp2.frozen(SPACE) is None
    admin.round_after()
    assert admin.wp2.frozen(SPACE) is not None and admin.rows() == [(SPACE, "closing")]
