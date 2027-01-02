# SPDX-License-Identifier: AGPL-3.0-only
"""Suspending, restoring and deactivating accounts through the admin API (AC12), and what
the owner of a suspended account learns about it."""

from __future__ import annotations

import json
import logging
from typing import Any
from urllib.parse import quote

import pytest
from synapse.api.errors import SynapseError
from synapse.logging.context import make_deferred_yieldable
from twisted.internet.defer import Deferred

from usir_synapse import UsirModule
from usir_synapse.common import constants
from usir_synapse.common.error_codes import USIR_AUTH_OWNS_COMMUNITIES
from usir_synapse.common.errors import UsirError
from usir_synapse.common.router import ADMIN_SESSION_COOKIE, AdminSession, Group
from usir_synapse.common.testing import (
    FakeAdminApi,
    FakeModuleApi,
    FakeRequest,
    FakeUser,
    resolve,
    started,
)
from usir_synapse.common.tunables import TunableError
from usir_synapse.governance import Governance
from usir_synapse.governance.accounts import PAGE_SIZE, Sanction, decode_cursor
from usir_synapse.governance.told import MESSAGE_MAX, Told
from usir_synapse.governance.usage import DAY_MS

HERE = "hs1.usir.test"
COOKIE = "session-of-ak"
ALICE = f"@u{'a' * 16}:{HERE}"
BOB = f"@u{'b' * 16}:{HERE}"
KEY = f"@k{'c' * 32}:{HERE}"
ELSEWHERE = f"@u{'d' * 16}:hs2.usir.test"
APPEAL_MS = 30 * DAY_MS
#: What an operator tells the owner of an account.
TOLD = {"reason": "spam", "message": "Ads in three communities.\nTo appeal: ops@example.org"}


class Sessions:
    async def verify(self, token: str) -> AdminSession | None:
        if token == COOKIE:
            return AdminSession(session_id="s1", actor="ak", expires_ts=2**50)
        return None


class Admin:
    def __init__(self) -> None:
        self.api = FakeModuleApi()
        self.module = UsirModule(  # type: ignore[arg-type]
            UsirModule.parse_config({"subpackages": ["governance"]}),
            self.api,
            http=FakeAdminApi(self.api),
        )
        self.module.ctx.router.install_admin_sessions(Sessions(), owner="test")
        self.suspended: list[str] = []
        self.owners: set[str] = set()
        self.module.ctx.hooks.account_suspended.register("test", self._on_suspended)
        self.module.ctx.hooks.before_deactivate.register("test", self._before_deactivate)
        assert resolve(self.module.started)
        for user_id in (ALICE, BOB):
            self.account(user_id, age_ms=90 * DAY_MS)

    async def _on_suspended(self, user_id: str) -> None:
        self.suspended.append(user_id)

    async def _before_deactivate(self, user_id: str) -> None:
        if user_id in self.owners:  # as WP2 refuses while the account owns communities
            raise UsirError(USIR_AUTH_OWNS_COMMUNITIES, count=1)

    @property
    def governance(self) -> Governance:
        part = self.module.part("governance")
        assert isinstance(part, Governance)
        return part

    @property
    def now(self) -> int:
        return self.api.clock.now_ms

    def account(self, user_id: str, *, age_ms: int = 0) -> str:
        self.api.users[user_id] = FakeUser(creation_ts=(self.now - age_ms) // 1000)
        return user_id

    def call(
        self,
        method: str,
        path: str,
        body: Any = None,
        *,
        query: dict[str, str] | None = None,
        cookie: str | None = COOKIE,
    ) -> tuple[int, dict[str, Any]]:
        request = FakeRequest(
            method,
            constants.HTTP_ADMIN_V1 + path,
            json_body=body,
            query=query,
            headers={"Content-Type": "application/json"},
            cookies={ADMIN_SESSION_COOKIE: cookie} if cookie is not None else None,
        )
        try:
            return resolve(self.module.ctx.router.dispatch(Group.ADMIN, request))  # type: ignore[arg-type]
        except SynapseError as e:
            return e.code, e.error_dict(None)

    def get(self, user_id: str) -> tuple[int, dict[str, Any]]:
        return self.call("GET", "/accounts/" + quote(user_id, safe=""))

    def suspend(
        self, user_id: str, note: str | None = None, told: Any = None
    ) -> tuple[int, dict[str, Any]]:
        parts = {"note": note, "told": told}
        body = {"v": 1} | {name: part for name, part in parts.items() if part is not None}
        return self.call("PUT", f"/accounts/{quote(user_id, safe='')}/suspension", body)

    def standing(self, user_id: str) -> dict[str, Any]:
        """The suspension as the owner's app learns of it; empty when there is none."""
        localpart = user_id[1:].split(":")[0]
        request = FakeRequest(
            "GET",
            constants.HTTP_CLIENT_V1 + "/account/standing",
            access_token=self.api.login(localpart),
        )
        status, answer = resolve(self.module.ctx.router.dispatch(Group.CLIENT, request))  # type: ignore[arg-type]
        assert status == 200 and answer["v"] == 1 and answer.keys() <= {"v", "suspension"}
        return answer.get("suspension", {})

    def unsuspend(self, user_id: str) -> tuple[int, dict[str, Any]]:
        return self.call("DELETE", f"/accounts/{quote(user_id, safe='')}/suspension")

    def deactivate(
        self, user_id: str, confirm: str | None = None, note: str | None = None
    ) -> tuple[int, dict[str, Any]]:
        body: dict[str, Any] = {"v": 1, "confirm_user_id": confirm or user_id}
        if note is not None:
            body["note"] = note
        return self.call("POST", f"/accounts/{quote(user_id, safe='')}/deactivation", body)

    def listed(self, state: str, cursor: str | None = None) -> tuple[int, dict[str, Any]]:
        query = {"state": state} if cursor is None else {"state": state, "cursor": cursor}
        return self.call("GET", "/accounts", query=query)

    def actions(self) -> list[tuple[str, str, str, str | None]]:
        rows = resolve(self.governance.log.recent())
        return [(a.actor, a.action, a.target, a.note) for a in reversed(rows)]

    def usage_check(self, user_id: str) -> None:
        resolve(self.module.ctx.usage.check(user_id, "dm.request"))

    def tune(self, **values: Any) -> None:
        resolve(self.module.ctx.tunables.update({f"governance.{k}": v for k, v in values.items()}))

    def suspend_until_the_appeal_is_over(self, user_id: str, note: str | None = None) -> None:
        assert self.suspend(user_id, note)[0] == 200
        self.api.advance(APPEAL_MS)


@pytest.fixture
def admin() -> Admin:
    return Admin()


def test_an_active_account_shows_its_state_and_tier(admin: Admin) -> None:
    st, res = admin.get(ALICE)
    assert st == 200
    assert res["account"] == {
        "user_id": ALICE,
        "state": "active",
        "created_ts": admin.api.users[ALICE].creation_ts * 1000,
        "tier": "standard",
    }


def test_an_account_shows_what_everybody_sees_of_it(admin: Admin) -> None:
    name, avatar = "客服小王", f"mxc://{HERE}/ZGllIEthdHpl"
    admin.api.users[ALICE].displayname = name
    admin.api.users[ALICE].avatar_url = avatar
    account = admin.get(ALICE)[1]["account"]
    assert (account["name"], account["avatar"]) == (name, avatar)
    # It stays with the account whatever is done to it, and in the list too.
    for answer in (admin.suspend(ALICE), admin.suspend(ALICE, "again")):
        assert (answer[1]["account"]["name"], answer[1]["account"]["avatar"]) == (name, avatar)
    [listed] = admin.listed("suspended")[1]["items"]
    assert (listed["name"], listed["avatar"]) == (name, avatar)
    _, answer = admin.unsuspend(ALICE)
    assert (answer["account"]["name"], answer["account"]["avatar"]) == (name, avatar)
    # A picture that is none of a Matrix server's files is no picture for the app either.
    admin.api.users[ALICE].avatar_url = "https://example.org/me.png"
    admin.api.users[ALICE].displayname = ""
    assert {"name", "avatar"}.isdisjoint(admin.get(ALICE)[1]["account"])


def test_a_new_key_identity_account_shows_the_low_tier(admin: Admin) -> None:
    admin.account(KEY, age_ms=DAY_MS)
    created_ms = admin.api.users[KEY].creation_ts * 1000
    st, res = admin.get(KEY)
    assert st == 200
    assert res["account"]["tier"] == "low"
    assert res["account"]["tier_upgrade_ts"] == created_ms + 7 * DAY_MS


def test_a_suspension_takes_effect_at_once_and_starts_the_appeal_period(admin: Admin) -> None:
    admin.usage_check(ALICE)
    st, res = admin.suspend(ALICE, "sends spam")
    assert st == 200
    account = res["account"]
    assert account["state"] == "suspended"
    assert account["suspended_ts"] == admin.now
    assert account["appeal_until_ts"] == admin.now + APPEAL_MS
    assert account["note"] == "sends spam"
    assert admin.api.users[ALICE].suspended
    with pytest.raises(SynapseError) as refused:
        admin.usage_check(ALICE)
    assert (refused.value.code, refused.value.errcode) == (403, "M_USER_SUSPENDED")
    admin.usage_check(BOB)
    assert admin.suspended == [ALICE]
    assert admin.actions() == [("ak", "account.suspend", ALICE, "sends spam")]
    assert admin.get(ALICE)[1]["account"] == account


def test_suspending_again_changes_only_the_note(admin: Admin) -> None:
    _, first = admin.suspend(ALICE, "first")
    admin.api.advance(60_000)
    st, again = admin.suspend(ALICE, "second")
    assert st == 200
    for key in ("suspended_ts", "appeal_until_ts"):
        assert again["account"][key] == first["account"][key]
    assert again["account"]["note"] == "second"
    # The other sub-packages hear of it each time: the first may have failed before that.
    assert admin.suspended == [ALICE] * 2
    assert [a[1] for a in admin.actions()] == ["account.suspend", "account.note"]


def test_the_owner_learns_that_the_account_is_suspended_and_why(admin: Admin) -> None:
    assert admin.standing(ALICE) == {}
    st, res = admin.suspend(ALICE, "seen in report r_1, reported by Bob", TOLD)
    assert st == 200
    assert res["account"]["told"] == TOLD
    times = {"since_ts": admin.now, "appeal_until_ts": admin.now + APPEAL_MS}
    admin.api.advance(60_000)
    assert admin.standing(ALICE) == {**times, **TOLD}  # and not the note
    assert admin.standing(BOB) == {}
    assert admin.get(ALICE)[1] == res
    assert admin.listed("suspended")[1]["items"] == [res["account"]]


def test_an_operator_may_say_nothing(admin: Admin) -> None:
    times = {"since_ts": admin.now, "appeal_until_ts": admin.now + APPEAL_MS}
    for told in (None, {}, {"reason": None, "message": None}):
        assert "told" not in admin.suspend(ALICE, "for us", told)[1]["account"]
        assert admin.standing(ALICE) == times
    assert admin.actions() == [("ak", "account.suspend", ALICE, "for us")]
    for told in ({"reason": "scam"}, {"message": "Ask us."}):
        assert admin.suspend(ALICE, "for us", told)[1]["account"]["told"] == told
        assert admin.standing(ALICE) == {**times, **told}


def test_what_the_owner_is_told_can_be_changed(admin: Admin) -> None:
    admin.suspend(ALICE, "note", TOLD)
    begun = admin.now
    admin.api.advance(60_000)
    corrected = {**TOLD, "reason": "scam"}
    for told in (corrected, corrected, None):
        st, res = admin.suspend(ALICE, "note", told)
        assert st == 200 and res["account"].get("told") == told
        assert res["account"]["suspended_ts"] == begun
    assert admin.standing(ALICE) == {"since_ts": begun, "appeal_until_ts": begun + APPEAL_MS}
    # What is as before is not an action.
    actions = admin.actions()
    assert [a[1] for a in actions] == ["account.suspend"] + ["account.tell"] * 3
    assert [json.loads(a[3] or "") for a in actions[1:]] == [TOLD, corrected, {}]


@pytest.mark.parametrize(
    "told",
    [
        "spam",
        [],
        {"reason": 1},
        {"reason": "Not a reason"},
        {"reason": "a" * 33},
        {"message": 1},
        {"message": ""},
        {"message": " \n"},
        {"message": "x" * (MESSAGE_MAX + 1)},
        {"message": "nothing\x00more"},
        {"message": "half of a pair \ud800"},
    ],
)
def test_what_cannot_be_told_suspends_nobody(admin: Admin, told: Any) -> None:
    st, res = admin.suspend(ALICE, "note", told)
    assert (st, res["errcode"]) == (400, "M_INVALID_PARAM")
    assert not admin.api.users[ALICE].suspended
    assert admin.actions() == []


def test_the_longest_words(admin: Admin) -> None:
    told = {"reason": "a" * 32, "message": "字" * MESSAGE_MAX}
    assert admin.suspend(ALICE, None, told)[0] == 200
    assert admin.standing(ALICE).items() >= told.items()


def test_nothing_of_a_lifted_suspension_comes_back(admin: Admin) -> None:
    admin.suspend(ALICE, "note", TOLD)
    admin.unsuspend(ALICE)
    assert admin.standing(ALICE) == {}
    assert "told" not in admin.get(ALICE)[1]["account"]
    admin.suspend(ALICE)
    assert not TOLD.keys() & admin.standing(ALICE).keys()


def test_nobody_else_is_told(admin: Admin, caplog: pytest.LogCaptureFixture) -> None:
    with caplog.at_level(logging.DEBUG):
        admin.suspend(ALICE, "note", TOLD)
        admin.standing(ALICE)
    assert "account.tell" in caplog.text and "Ads in three" not in caplog.text
    request = FakeRequest("GET", constants.HTTP_CLIENT_V1 + "/account/standing")
    with pytest.raises(SynapseError) as refused:
        resolve(admin.module.ctx.router.dispatch(Group.CLIENT, request))  # type: ignore[arg-type]
    assert (refused.value.code, refused.value.errcode) == (401, "M_MISSING_TOKEN")


def test_lifting_a_suspension_restores_the_account(admin: Admin) -> None:
    admin.suspend(ALICE, "mistake")
    st, res = admin.unsuspend(ALICE)
    assert st == 200
    assert res["account"]["state"] == "active"
    assert not {"suspended_ts", "appeal_until_ts", "note"} & set(res["account"])
    assert not admin.api.users[ALICE].suspended
    admin.usage_check(ALICE)
    assert admin.listed("suspended")[1]["items"] == []
    st, res = admin.unsuspend(ALICE)
    assert (st, res["errcode"]) == (409, "USIR_GOVERNANCE_NOT_SUSPENDED")
    assert [a[1] for a in admin.actions()] == ["account.suspend", "account.unsuspend"]


def test_deactivation_waits_for_the_end_of_the_appeal_period(admin: Admin) -> None:
    _, suspended = admin.suspend(ALICE, "sends spam")
    appeal_until = suspended["account"]["appeal_until_ts"]
    admin.api.advance(APPEAL_MS - 1)
    st, res = admin.deactivate(ALICE)
    assert (st, res["errcode"]) == (409, "USIR_GOVERNANCE_APPEAL_PERIOD")
    assert res["appeal_until_ts"] == appeal_until
    assert not admin.api.users[ALICE].deactivated
    admin.api.advance(1)
    st, res = admin.deactivate(ALICE)
    assert st == 200
    account = res["account"]
    assert account["state"] == "deactivated"
    assert account["deactivated_ts"] == admin.now
    assert account["note"] == "sends spam"
    assert not {"suspended_ts", "appeal_until_ts"} & set(account)
    user = admin.api.users[ALICE]
    assert user.deactivated and user.erased
    assert [a[1] for a in admin.actions()] == ["account.suspend", "account.deactivate"]


def test_the_deactivation_note_replaces_the_suspension_note(admin: Admin) -> None:
    admin.suspend_until_the_appeal_is_over(ALICE, "first")
    st, res = admin.deactivate(ALICE, note="appeal refused")
    assert st == 200 and res["account"]["note"] == "appeal refused"
    assert admin.actions()[-1] == ("ak", "account.deactivate", ALICE, "appeal refused")


def test_only_a_suspended_account_can_be_deactivated(admin: Admin) -> None:
    st, res = admin.deactivate(ALICE)
    assert (st, res["errcode"]) == (409, "USIR_GOVERNANCE_NOT_SUSPENDED")
    assert not admin.api.users[ALICE].deactivated


def test_deactivation_must_repeat_the_account_id(admin: Admin) -> None:
    admin.suspend_until_the_appeal_is_over(ALICE)
    path = f"/accounts/{quote(ALICE, safe='')}/deactivation"
    st, res = admin.call("POST", path, {"v": 1})
    assert (st, res["errcode"]) == (400, "M_MISSING_PARAM")
    st, res = admin.deactivate(ALICE, confirm=BOB)
    assert (st, res["errcode"]) == (400, "M_INVALID_PARAM")
    assert not admin.api.users[ALICE].deactivated


def test_an_account_that_owns_communities_is_not_deactivated(admin: Admin) -> None:
    admin.suspend_until_the_appeal_is_over(ALICE)
    admin.owners.add(ALICE)
    st, res = admin.deactivate(ALICE)
    assert (st, res["errcode"], res["count"]) == (409, "USIR_AUTH_OWNS_COMMUNITIES", 1)
    assert not admin.api.users[ALICE].deactivated
    assert admin.get(ALICE)[1]["account"]["state"] == "suspended"
    admin.owners.clear()
    assert admin.deactivate(ALICE)[0] == 200


def test_deactivation_is_final(admin: Admin) -> None:
    admin.suspend_until_the_appeal_is_over(ALICE)
    _, done = admin.deactivate(ALICE)
    admin.api.advance(60_000)
    for st, res in (admin.suspend(ALICE), admin.unsuspend(ALICE)):
        assert (st, res["errcode"]) == (404, "M_NOT_FOUND")
    st, again = admin.deactivate(ALICE)
    assert st == 200 and again == done
    assert admin.get(ALICE)[1]["account"] == done["account"]
    assert [a[1] for a in admin.actions()] == ["account.suspend", "account.deactivate"]


def test_the_appeal_period_is_fixed_when_the_suspension_begins(admin: Admin) -> None:
    admin.suspend(ALICE)
    admin.tune(appeal_period_days=7)
    _, res = admin.suspend(BOB)
    assert res["account"]["appeal_until_ts"] == admin.now + 7 * DAY_MS
    admin.api.advance(7 * DAY_MS)
    assert admin.deactivate(ALICE)[1]["errcode"] == "USIR_GOVERNANCE_APPEAL_PERIOD"
    assert admin.deactivate(BOB)[0] == 200


@pytest.mark.parametrize("days", [0, 6])
def test_nobody_sets_the_appeal_period_below_a_week(admin: Admin, days: int) -> None:
    with pytest.raises(TunableError, match="at least 7"):
        admin.tune(appeal_period_days=days)
    _, res = admin.suspend(ALICE)
    assert res["account"]["appeal_until_ts"] == admin.now + APPEAL_MS


def test_only_accounts_of_this_server(admin: Admin) -> None:
    for st, res in (
        admin.get(ELSEWHERE),
        admin.suspend(ELSEWHERE),
        admin.unsuspend(ELSEWHERE),
        admin.deactivate(ELSEWHERE),
    ):
        assert (st, res["errcode"]) == (409, "USIR_GOVERNANCE_NOT_LOCAL")
    assert admin.actions() == []


def test_unknown_and_malformed_accounts(admin: Admin) -> None:
    unknown = f"@u{'z' * 16}:{HERE}"
    for st, res in (admin.get(unknown), admin.suspend(unknown), admin.deactivate(unknown)):
        assert (st, res["errcode"]) == (404, "M_NOT_FOUND")
    for bad in (
        "alice",
        "@Alice:hs1.usir.test",
        "@alice:HS1.usir.test",
        "@" + "a" * 255 + ":" + HERE,
    ):
        st, res = admin.get(bad)
        assert (st, res["errcode"]) == (400, "M_INVALID_PARAM")
    assert admin.actions() == []


def test_the_service_account_cannot_be_suspended(admin: Admin) -> None:
    service = admin.module.ctx.service.user_id
    st, res = admin.suspend(service)
    assert (st, res["errcode"]) == (400, "M_INVALID_PARAM")
    assert not admin.api.users[service].suspended


def test_the_routes_need_the_admin_session(admin: Admin) -> None:
    path = f"/accounts/{quote(ALICE, safe='')}/suspension"
    st, res = admin.call("PUT", path, {"v": 1}, cookie=None)
    assert (st, res["errcode"]) == (401, "USIR_ADMIN_SESSION_REQUIRED")
    st, res = admin.call("GET", "/accounts", query={"state": "suspended"}, cookie="forged")
    assert (st, res["errcode"]) == (401, "USIR_ADMIN_SESSION_INVALID")
    assert not admin.api.users[ALICE].suspended


def test_a_suspension_made_outside_this_api_is_taken_over(admin: Admin) -> None:
    resolve(admin.module.ctx.admin.set_suspended(ALICE, True))
    admin.api.advance(60_000)
    st, res = admin.get(ALICE)
    assert st == 200
    account = res["account"]
    assert account["state"] == "suspended"
    assert account["suspended_ts"] == admin.now
    assert account["appeal_until_ts"] == admin.now + APPEAL_MS
    assert admin.deactivate(ALICE)[1]["errcode"] == "USIR_GOVERNANCE_APPEAL_PERIOD"
    assert [item["user_id"] for item in admin.listed("suspended")[1]["items"]] == [ALICE]


def test_an_owner_who_asks_first_starts_the_appeal_period(admin: Admin) -> None:
    resolve(admin.module.ctx.admin.set_suspended(ALICE, True))
    admin.api.advance(60_000)
    asked = {"since_ts": admin.now, "appeal_until_ts": admin.now + APPEAL_MS}
    assert admin.standing(ALICE) == asked
    admin.api.advance(60_000)
    assert admin.suspend(ALICE, "note", TOLD)[1]["account"]["suspended_ts"] == asked["since_ts"]
    assert admin.standing(ALICE) == {**asked, **TOLD}


def test_an_app_that_asks_while_the_operator_suspends_undoes_nothing(admin: Admin) -> None:
    """Between Synapse's suspension and the row, the account looks as if it had been
    suspended outside this API; what the app's question writes must not stay."""
    sanctions = admin.governance.accounts._sanctions
    get, put = sanctions.get, sanctions.put
    begun = admin.now

    async def get_late(user_id: str) -> Any:
        before = await get(user_id)
        sanctions.get = get  # type: ignore[method-assign]
        assert before is None
        await put(Sanction(ALICE, "suspended", begun, begun, begun + 1, None, "n", Told(**TOLD)))
        return before

    resolve(admin.module.ctx.admin.set_suspended(ALICE, True))
    sanctions.get = get_late  # type: ignore[method-assign]
    admin.api.advance(5)
    asked = {"since_ts": begun, "appeal_until_ts": begun + 1}
    assert admin.standing(ALICE) == {**asked, **TOLD}
    assert admin.get(ALICE)[1]["account"]["note"] == "n"


def test_who_restores_an_account_that_is_being_deactivated_hears_that_it_is_gone(
    admin: Admin, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Synapse needs a while for that, and nothing brings the account back."""
    admin.suspend_until_the_appeal_is_over(ALICE, None)
    accounts = admin.governance.accounts
    deactivate, synapse = accounts._admin.deactivate, Deferred[None]()

    async def slowly(user_id: str, *, erase: bool = False) -> None:
        await make_deferred_yieldable(synapse)
        await deactivate(user_id, erase=erase)

    monkeypatch.setattr(accounts._admin, "deactivate", slowly)
    deactivated = started(accounts.deactivate("ak", ALICE, None))
    restored = started(accounts.unsuspend("bo", ALICE))
    # Another account does not wait for this one.
    assert admin.suspend(BOB)[0] == 200
    assert not deactivated.called and not restored.called
    synapse.callback(None)
    assert resolve(deactivated)["state"] == "deactivated"
    with pytest.raises(SynapseError) as refused:
        resolve(restored)
    assert refused.value.code == 404
    assert ("bo", "account.unsuspend", ALICE, None) not in admin.actions()


def test_an_app_that_asks_in_the_middle_of_a_suspension_hears_why(
    admin: Admin, monkeypatch: pytest.MonkeyPatch
) -> None:
    accounts = admin.governance.accounts
    put, database = accounts._sanctions.put, Deferred[None]()

    async def slowly(row: Sanction, **along: Any) -> None:
        await make_deferred_yieldable(database)
        await put(row, **along)

    monkeypatch.setattr(accounts._sanctions, "put", slowly)
    suspended = started(accounts.suspend("ak", ALICE, "note", Told(**TOLD)))
    asked = started(accounts.standing(ALICE))
    seen = started(accounts.get(ALICE))
    database.callback(None)
    assert resolve(suspended)["told"] == resolve(seen)["told"] == TOLD
    assert resolve(asked)["suspension"].items() >= TOLD.items()
    assert admin.get(ALICE)[1]["account"]["note"] == "note"


def test_a_suspension_lifted_outside_this_api_is_forgotten(admin: Admin) -> None:
    admin.suspend(ALICE, "note")
    resolve(admin.module.ctx.admin.set_suspended(ALICE, False))
    assert admin.listed("suspended")[1]["items"] == []
    st, res = admin.get(ALICE)
    assert st == 200 and res["account"]["state"] == "active" and "note" not in res["account"]


def test_a_list_that_forgets_a_lifted_suspension_leaves_the_next_one_alone(
    admin: Admin, monkeypatch: pytest.MonkeyPatch
) -> None:
    admin.suspend(ALICE, "note")
    resolve(admin.module.ctx.admin.set_suspended(ALICE, False))
    accounts = admin.governance.accounts
    get, database = accounts._sanctions.get, Deferred[None]()

    async def slowly_at_first(user_id: str) -> Sanction | None:
        monkeypatch.setattr(accounts._sanctions, "get", get)
        await make_deferred_yieldable(database)
        return await get(user_id)

    monkeypatch.setattr(accounts._sanctions, "get", slowly_at_first)
    listed = started(accounts.page("suspended", None))
    suspended = started(accounts.suspend("ak", ALICE, "again", Told(**TOLD)))
    database.callback(None)
    assert resolve(listed)["items"] == []
    assert resolve(suspended)["note"] == "again"
    assert admin.get(ALICE)[1]["account"]["note"] == "again"


def test_an_interrupted_deactivation_is_finished(admin: Admin) -> None:
    admin.suspend_until_the_appeal_is_over(ALICE, "note")
    admin.api.users[ALICE].deactivated = True  # Synapse finished, the row was not written
    admin.api.advance(60_000)
    st, res = admin.get(ALICE)
    assert st == 200
    assert res["account"]["state"] == "deactivated"
    assert res["account"]["deactivated_ts"] == admin.now
    assert admin.listed("suspended")[1]["items"] == []
    assert [i["user_id"] for i in admin.listed("deactivated")[1]["items"]] == [ALICE]
    assert admin.deactivate(ALICE)[0] == 200


def test_an_account_deleted_by_its_owner_is_only_shown(admin: Admin) -> None:
    admin.api.users[ALICE].deactivated = True
    st, res = admin.get(ALICE)
    assert st == 200 and res["account"]["state"] == "deactivated"
    assert "deactivated_ts" not in res["account"]
    assert admin.deactivate(ALICE)[:1] == (404,)
    assert admin.listed("deactivated")[1]["items"] == []


def test_the_lists_come_newest_first_in_pages(admin: Admin) -> None:
    users = [admin.account(f"@u{i:016d}:{HERE}") for i in range(PAGE_SIZE + 3)]
    for user_id in users:
        assert admin.suspend(user_id)[0] == 200
        admin.api.advance(1000)
    st, first = admin.listed("suspended")
    assert st == 200
    newest = list(reversed(users))
    assert [i["user_id"] for i in first["items"]] == newest[:PAGE_SIZE]
    st, second = admin.listed("suspended", first["next_cursor"])
    assert st == 200
    assert [i["user_id"] for i in second["items"]] == newest[PAGE_SIZE:]
    assert "next_cursor" not in second
    assert admin.listed("deactivated")[1] == {"v": 1, "items": []}


def test_accounts_suspended_in_the_same_millisecond_are_all_listed(admin: Admin) -> None:
    users = [admin.account(f"@u{i:016d}:{HERE}") for i in range(PAGE_SIZE + 1)]
    for user_id in users:
        admin.suspend(user_id)
    _, first = admin.listed("suspended")
    _, second = admin.listed("suspended", first["next_cursor"])
    seen = [i["user_id"] for i in first["items"] + second["items"]]
    assert sorted(seen) == sorted(users) and len(seen) == len(users)


@pytest.mark.parametrize(
    ("query", "errcode"),
    [
        ({}, "M_MISSING_PARAM"),
        ({"state": "active"}, "M_INVALID_PARAM"),
        ({"state": "suspended", "cursor": "!!"}, "M_INVALID_PARAM"),
        ({"state": "suspended", "cursor": "A" * 401}, "M_INVALID_PARAM"),
        ({"state": "suspended", "cursor": "MTIzfGFsaWNl"}, "M_INVALID_PARAM"),  # 123|alice
    ],
)
def test_malformed_list_requests(admin: Admin, query: dict[str, str], errcode: str) -> None:
    st, res = admin.call("GET", "/accounts", query=query)
    assert (st, res["errcode"]) == (400, errcode)


def test_cursors_name_a_position(admin: Admin) -> None:
    users = [admin.account(f"@u{i:016d}:{HERE}") for i in range(PAGE_SIZE + 1)]
    for user_id in users:
        admin.suspend(user_id)
    _, first = admin.listed("suspended")
    since_ts, user_id = decode_cursor(first["next_cursor"])
    assert since_ts == admin.now and user_id == first["items"][-1]["user_id"]
