# SPDX-License-Identifier: AGPL-3.0-only
"""Usage check, room kinds and hooks: the points where sub-packages meet."""

from __future__ import annotations

from typing import Any

import pytest

from usir_synapse.common.errors import UsirError
from usir_synapse.common.hooks import Handler, Hooks
from usir_synapse.common.rooms import NOT_OURS, RoomClass, RoomKind, RoomKinds
from usir_synapse.common.testing import resolve
from usir_synapse.common.usage import Usage, UsageLimitExceeded, refuse

# -- usage -------------------------------------------------------------------------


def test_usage_allows_everything_by_default() -> None:
    resolve(Usage().check("@a:hs1.usir.test", "dm.request", target="@b:hs1.usir.test"))


def test_usage_checker_can_refuse() -> None:
    seen: list[tuple[str, str, dict[str, Any]]] = []

    class Tiers:
        async def check(self, user_id: str, action: str, params: dict[str, Any]) -> None:
            seen.append((user_id, action, params))
            if action == "community.create":
                refuse(action)

    usage = Usage()
    usage.install(Tiers(), owner="wp10")
    resolve(usage.check("@a:hs1.usir.test", "media.upload", size=10))
    with pytest.raises(UsirError) as raised:
        resolve(usage.check("@a:hs1.usir.test", "community.create"))
    assert (raised.value.code, raised.value.errcode) == (403, "USIR_USAGE_LIMIT_EXCEEDED")
    assert raised.value.error_dict(None)["action"] == "community.create"
    assert seen[0] == ("@a:hs1.usir.test", "media.upload", {"size": 10})
    with pytest.raises(RuntimeError, match="wp10"):
        usage.install(Tiers(), owner="wp1")


def test_a_refusal_can_say_when_to_try_again() -> None:
    with pytest.raises(UsageLimitExceeded) as raised:
        refuse("dm.request", retry_in_ms=1500)
    assert (raised.value.action, raised.value.retry_in_ms) == ("dm.request", 1500)
    # The answer of USIR_USAGE_LIMIT_EXCEEDED itself only carries the action.
    assert raised.value.params == {"action": "dm.request"}
    with pytest.raises(UsageLimitExceeded) as raised:
        refuse("dm.nudge")
    assert raised.value.retry_in_ms is None
    for bad in (-1, 1.5, True, "1"):
        with pytest.raises(ValueError):
            refuse("dm.nudge", retry_in_ms=bad)  # type: ignore[arg-type]


@pytest.mark.parametrize(
    "action", ["upload", "Media.upload", "media.", "media.Upload", "a.b.c", "media.upload\n"]
)
def test_usage_action_names(action: str) -> None:
    with pytest.raises(ValueError):
        resolve(Usage().check("@a:hs1.usir.test", action))


def test_limits_stay_as_they_are_until_a_checker_scales_them() -> None:
    assert resolve(Usage().scale("@a:hs1.usir.test", 12)) == 12

    class Old:  # written before scale existed
        async def check(self, user_id: str, action: str, params: dict[str, Any]) -> None:
            return None

    usage = Usage()
    usage.install(Old(), owner="wp10")
    assert resolve(usage.scale("@a:hs1.usir.test", 12)) == 12


@pytest.mark.parametrize(
    ("limit", "given", "expected"),
    [
        (10, 2, 2),
        (12, 3, 3),
        (10, 30, 30),
        (0, 0, 0),
        (10, 0, 10),  # a positive limit stays at least 1: invalid, the normal one
        (10, -1, 10),
        (10, 2.0, 10),
        (10, True, 10),
        (10, "2", 10),
        (10, None, 10),
    ],
)
def test_the_checker_scales_limits(
    limit: int, given: Any, expected: int, caplog: pytest.LogCaptureFixture
) -> None:
    class Tiers:
        async def check(self, user_id: str, action: str, params: dict[str, Any]) -> None:
            return None

        async def scale(self, user_id: str, limit: int) -> Any:
            return given if user_id == "@new:hs1.usir.test" else limit

    usage = Usage()
    usage.install(Tiers(), owner="wp10")
    assert resolve(usage.scale("@new:hs1.usir.test", limit)) == expected
    assert resolve(usage.scale("@old:hs1.usir.test", limit)) == limit
    invalid = expected != given or isinstance(given, bool | float)
    assert ("invalid limit" in caplog.text) is invalid
    assert "@new" not in caplog.text


# -- room kinds ----------------------------------------------------------------------


def test_room_class_invariants() -> None:
    RoomClass(RoomKind.DM)
    RoomClass(RoomKind.SPACE, space_id="!s")
    channel = RoomClass(RoomKind.CHAT, space_id="!s", channel_key="general")
    assert channel.is_channel and not RoomClass(RoomKind.SPACE, space_id="!s").is_channel
    for kwargs in (
        {"kind": RoomKind.DM, "space_id": "!s"},
        {"kind": RoomKind.SPACE},
        {"kind": RoomKind.CHAT, "space_id": "!s"},
        {"kind": RoomKind.FILES, "channel_key": "files"},
        {"kind": RoomKind.SPACE, "space_id": "!s", "channel_key": "x"},
    ):
        with pytest.raises(ValueError):
            RoomClass(**kwargs)  # type: ignore[arg-type]


def answer(table: dict[str, RoomClass]) -> Any:
    async def classify(room_id: str) -> RoomClass | None:
        return table.get(room_id)

    return classify


def test_classify_asks_every_classifier(caplog: pytest.LogCaptureFixture) -> None:
    kinds = RoomKinds()
    assert resolve(kinds.classify("!x")) == NOT_OURS
    dm = RoomClass(RoomKind.DM)
    space = RoomClass(RoomKind.SPACE, space_id="!s")
    kinds.register("dm", answer({"!d": dm, "!both": dm}))
    kinds.register("community", answer({"!s": space, "!both": space}))
    assert resolve(kinds.classify("!d")) == dm
    assert resolve(kinds.classify("!s")) == space
    assert resolve(kinds.classify("!other")) == NOT_OURS
    assert resolve(kinds.classify("!both")) == NOT_OURS  # disagreement: neither wins
    assert "disagree" in caplog.text
    with pytest.raises(RuntimeError):
        kinds.register("dm", answer({}))


def test_remote_classifiers_answer_only_when_asked(caplog: pytest.LogCaptureFixture) -> None:
    kinds = RoomKinds()
    ours = RoomClass(RoomKind.SPACE, space_id="!s")
    theirs = RoomClass(RoomKind.SPACE, space_id="!r")
    channel = RoomClass(RoomKind.ANNOUNCEMENT, space_id="!r", channel_key="announcements")
    kinds.register("community", answer({"!s": ours, "!both": ours}))
    kinds.register("community", answer({"!r": theirs, "!both": theirs}), remote=True)
    kinds.register("other", answer({"!a": channel, "!r": channel}), remote=True)
    assert resolve(kinds.classify("!s")) == resolve(kinds.classify("!s", remote=True)) == ours
    assert resolve(kinds.classify("!a")) == NOT_OURS  # only this server's rooms by default
    assert resolve(kinds.classify("!a", remote=True)) == channel
    assert resolve(kinds.classify("!both", remote=True)) == ours  # this server's answer first
    assert resolve(kinds.classify("!x", remote=True)) == NOT_OURS
    assert resolve(kinds.classify("!r", remote=True)) == NOT_OURS  # disagreement
    assert "disagree" in caplog.text
    with pytest.raises(RuntimeError, match="remote room classifier twice"):
        kinds.register("community", answer({}), remote=True)


# -- hooks -------------------------------------------------------------------------------


def test_hooks_stop_at_the_first_refusal() -> None:
    hooks = Hooks()
    ran: list[str] = []

    async def first(user_id: str) -> None:
        ran.append("first")

    async def refuses(user_id: str) -> None:
        ran.append("refuses")
        raise UsirError("USIR_AUTH_OWNS_COMMUNITIES")

    async def never(user_id: str) -> None:
        ran.append("never")

    hooks.before_deactivate.register("wp1", first)
    hooks.before_deactivate.register("wp2", refuses)
    hooks.before_deactivate.register("wp10", never)
    with pytest.raises(UsirError):
        resolve(hooks.before_deactivate("@a:hs1.usir.test"))
    assert ran == ["first", "refuses"]
    assert hooks.before_deactivate.owners == ["wp1", "wp2", "wp10"]


def test_notifications_reach_everyone(caplog: pytest.LogCaptureFixture) -> None:
    hooks = Hooks()
    ran: list[str] = []

    async def broken(space_id: str) -> None:
        raise RuntimeError("bug")

    async def fine(space_id: str) -> None:
        ran.append(space_id)

    hooks.community_dissolved.register("wp10", broken)
    hooks.community_dissolved.register("wp2", fine)
    resolve(hooks.community_dissolved("!s"))
    assert ran == ["!s"]
    assert "wp10 handler of community_dissolved failed" in caplog.text


def test_a_question_has_an_answer_from_everybody() -> None:
    hooks = Hooks()

    def has(**part: int) -> Handler:
        async def answer(user_id: str) -> dict[str, int]:
            return part

        return answer

    assert resolve(hooks.own_data("@a:hs1.usir.test")) == {}
    hooks.own_data.register("wp1", has(logins=1))
    hooks.own_data.register("wp2", has(files=2))
    assert resolve(hooks.own_data("@a:hs1.usir.test")) == {"logins": 1, "files": 2}
    # Neither of two answers to the same is left out in silence, nor one that fails.
    hooks.own_data.register("wp3", has(logins=3))
    with pytest.raises(RuntimeError, match=r"wp3 .*\['logins'\]"):
        resolve(hooks.own_data("@a:hs1.usir.test"))


def test_all_hook_points_exist() -> None:
    hooks = Hooks()
    for name in (
        "before_deactivate",
        "freeze_community",
        "unfreeze_community",
        "close_community",
        "community_dissolved",
        "listing_changed",
        "account_suspended",
        "media_deleted",
        "own_data",
    ):
        assert getattr(hooks, name).name == name
