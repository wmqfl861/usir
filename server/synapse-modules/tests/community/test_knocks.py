# SPDX-License-Identifier: AGPL-3.0-only
"""What applicants answer is there only while they wait (``knocks``).

On a simulated homeserver: every way an application can end, what happens when something goes
wrong in between, and what Synapse still has of an answer in memory.
"""

from __future__ import annotations

import logging
from collections.abc import Callable
from dataclasses import replace
from typing import Any

import pytest
from synapse.module_api.errors import SynapseError
from test_reconciler import OWNER, channels, write
from wp2_fakes import MEMBER, SERVICE, FakeEvent, Server, start_server

from usir_synapse.common.testing import resolve
from usir_synapse.community import events as ev
from usir_synapse.community.reconciler import RETRY_MIN_MS

RITA = "@rita:hs2.usir.test"
SAM = "@sam:hs2.usir.test"
ANSWER = "我喜欢读书"


def community(server: Server) -> str:
    space_id = server.create_community("owner", join_mode="approval")
    server.settle()
    return space_id


def knock(server: Server, space_id: str, user: str = RITA, reason: Any = ANSWER) -> FakeEvent:
    return server.api.remote(user, user, space_id, "knock", reason=reason)


def act(server: Server, space_id: str, action: str, target: str = RITA) -> None:
    resolve(server.api.update_room_membership(OWNER, target, space_id, action))


def dissolve(server: Server, space_id: str) -> None:
    write(server, OWNER, space_id, ev.DISSOLVED, {"v": 1, "dissolved_ts": server.api.clock.now_ms})


def erased(server: Server, space_id: str) -> list[str]:
    """The events that were redacted in a space, in order; nobody but the service account
    does that."""
    redactions = [e for e in server.api.room(space_id).timeline if e.type == "m.room.redaction"]
    assert all(e.sender == SERVICE for e in redactions)
    return [e.redacts for e in redactions]


def noted(server: Server) -> list[str]:
    rows = server.api.db.query("SELECT event_id FROM usir_community_answers ORDER BY event_id")
    return [str(row[0]) for row in rows]


def let_in(server: Server, space_id: str) -> None:
    act(server, space_id, "invite")


def let_in_and_joined(server: Server, space_id: str) -> None:
    act(server, space_id, "invite")
    server.api.remote(RITA, RITA, space_id, "join")


def refused(server: Server, space_id: str) -> None:
    act(server, space_id, "kick")


def banned(server: Server, space_id: str) -> None:
    act(server, space_id, "ban")


def withdrawn(server: Server, space_id: str) -> None:
    server.api.remote(RITA, RITA, space_id, "leave")


ENDS = [let_in, let_in_and_joined, refused, banned, withdrawn]


@pytest.mark.parametrize("end", ENDS, ids=lambda end: end.__name__)
def test_the_answer_goes_when_the_application_is_over(end: Callable[[Server, str], None]) -> None:
    server = start_server()
    space_id = community(server)
    application = knock(server, space_id)
    server.settle()
    resolve(server.community.full_passes())
    server.settle()
    # It is there for as long as somebody has to decide.
    assert application.content["reason"] == ANSWER
    assert erased(server, space_id) == []
    end(server, space_id)
    server.settle()
    assert erased(server, space_id) == [application.event_id]
    # That there was an application is still to be seen.
    assert application.content == {"membership": "knock"}
    assert noted(server) == []
    resolve(server.community.full_passes())
    server.settle()
    assert erased(server, space_id) == [application.event_id]


def test_it_goes_however_soon_the_decision_comes() -> None:
    server = start_server()
    space_id = community(server)
    application = knock(server, space_id)
    act(server, space_id, "invite")  # before the reconciler looked at the application
    server.settle()
    assert erased(server, space_id) == [application.event_id]


def test_another_answer_takes_the_place_of_the_first() -> None:
    server = start_server()
    space_id = community(server)
    first = knock(server, space_id)
    server.settle()
    second = knock(server, space_id, reason="我想认识大家")
    server.settle()
    assert erased(server, space_id) == [first.event_id]
    assert second.content["reason"] == "我想认识大家"
    act(server, space_id, "kick")
    server.settle()
    assert erased(server, space_id) == [first.event_id, second.event_id]


def test_an_answer_that_comes_while_the_reconciler_is_at_work_stays(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A full pass reads who is there, and then can take minutes."""
    server = start_server()
    space_id = community(server)
    rooms, came = server.community.rooms, []
    read = rooms.members

    async def members(room_id: str, *, without: frozenset[str]) -> Any:
        found = await read(room_id, without=without)
        if room_id == space_id and not came:
            came.append(knock(server, space_id))
        return found

    monkeypatch.setattr(rooms, "members", members)
    resolve(server.community.full_passes())
    server.settle()
    [application] = came
    assert erased(server, space_id) == []
    assert (application.content["reason"], noted(server)) == (ANSWER, [application.event_id])


def test_only_the_answer_of_the_one_who_was_decided_about_goes() -> None:
    server = start_server()
    space_id = community(server)
    mine, other = knock(server, space_id), knock(server, space_id, SAM)
    server.settle()
    act(server, space_id, "invite")
    server.settle()
    assert erased(server, space_id) == [mine.event_id]
    assert other.content["reason"] == ANSWER
    assert noted(server) == [other.event_id]


@pytest.mark.parametrize("reason", [None, ""])
def test_there_is_nothing_to_erase_where_nobody_asked(reason: str | None) -> None:
    server = start_server()
    space_id = community(server)
    knock(server, space_id, reason=reason)
    server.settle()
    assert noted(server) == []
    act(server, space_id, "invite")
    server.settle()
    assert erased(server, space_id) == []


def test_whatever_stands_where_the_answer_should_be_goes_as_well() -> None:
    server = start_server()
    space_id = community(server)
    application = knock(server, space_id, reason={"text": [ANSWER]})
    server.settle()
    act(server, space_id, "kick")
    server.settle()
    assert erased(server, space_id) == [application.event_id]


def test_in_a_dissolved_community_it_goes_before_anybody_is_taken_out() -> None:
    server = start_server()
    space_id = community(server)
    act(server, space_id, "invite", SAM)
    server.api.remote(SAM, SAM, space_id, "join")
    application = knock(server, space_id)
    server.settle()
    dissolve(server, space_id)
    server.settle()
    timeline = server.api.room(space_id).timeline
    [redaction] = [e for e in timeline if e.type == "m.room.redaction"]
    assert redaction.redacts == application.event_id
    # Nobody else's server hears of anything once its users are out.
    out = [e for e in timeline if e.type == MEMBER and e.membership == "leave"]
    assert len(out) == 3
    assert all(timeline.index(redaction) < timeline.index(event) for event in out)
    assert noted(server) == []


def test_what_cannot_be_erased_now_is_erased_later(caplog: pytest.LogCaptureFixture) -> None:
    server = start_server()
    space_id = community(server)
    application = knock(server, space_id)
    server.settle()
    server.api.redaction_failures.append(SynapseError(503, "busy"))
    with caplog.at_level(logging.INFO, logger="usir_synapse.community"):
        act(server, space_id, "invite")
        server.api.advance(server.community.reconciler.debounce_ms)
    assert erased(server, space_id) == []
    assert noted(server) == [application.event_id]
    # Whoever was let in is in all the same, and the log names nobody.
    assert server.api.room(space_id).membership(RITA) == "invite"
    messages = [r.getMessage() for r in caplog.records]
    assert any("could not erase an answer" in message for message in messages)
    assert not any("rita" in m or space_id in m or ANSWER in m for m in messages)
    server.settle(horizon_ms=RETRY_MIN_MS)  # nothing else happens in the community meanwhile
    assert erased(server, space_id) == [application.event_id]
    assert noted(server) == []


def test_a_dissolved_community_is_over_when_all_answers_are_erased() -> None:
    server = start_server()
    space_id = community(server)
    application = knock(server, space_id)
    server.settle()
    server.api.redaction_failures.append(SynapseError(503, "busy"))
    dissolve(server, space_id)
    server.api.advance(server.community.reconciler.debounce_ms)
    # Everybody is out all the same.
    assert server.api.room(space_id).members() == {SERVICE}
    assert noted(server) == [application.event_id]
    server.settle(horizon_ms=RETRY_MIN_MS)
    assert erased(server, space_id) == [application.event_id]
    assert noted(server) == []
    row = resolve(server.community.store.space(space_id))
    assert row is not None and row.state == "dissolved"


def test_a_server_that_stopped_in_between_makes_up_for_it() -> None:
    server = start_server()
    space_id = community(server)
    application = knock(server, space_id)
    server.settle()
    act(server, space_id, "invite")
    server = server.restart()
    assert erased(server, space_id) == [application.event_id]


def test_an_answer_that_was_not_noted_as_it_came_is_noted_by_the_next_pass(
    monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    server = start_server()
    space_id = community(server)

    async def busy(*args: Any) -> None:
        raise RuntimeError("database is locked")

    with monkeypatch.context() as patch, caplog.at_level(logging.INFO, "usir_synapse.community"):
        patch.setattr(server.community.store, "note_answer", busy)
        application = knock(server, space_id)
    assert any("RuntimeError" in r.getMessage() for r in caplog.records)
    assert noted(server) == []
    server.settle()
    assert noted(server) == [application.event_id]
    act(server, space_id, "kick")
    server.settle()
    assert erased(server, space_id) == [application.event_id]


def test_what_is_erased_already_is_not_erased_again() -> None:
    """After a restore the table is as it was when the backup was made, while the other
    servers bring the redaction back."""
    server = start_server()
    space_id = community(server)
    application = knock(server, space_id)
    server.settle()
    bring_back = server.back_up()
    act(server, space_id, "invite")
    server.settle()
    assert erased(server, space_id) == [application.event_id]
    restored = bring_back()
    old = restored.api.stored_events[application.event_id]
    assert (old.content["reason"], noted(restored)) == (ANSWER, [application.event_id])
    old.content = {"membership": "knock"}  # what Synapse shows once it has the redaction
    act(restored, space_id, "invite")
    restored.settle()
    assert erased(restored, space_id) == []
    assert noted(restored) == []


def test_nothing_of_it_is_left_with_a_space_that_is_deleted() -> None:
    server = start_server()
    space_id = community(server)
    dissolve(server, space_id)
    server.settle()
    resolve(server.community.store.note_answer(space_id, RITA, "$late"))
    resolve(server.community.reconciler.delete_ended(0, 0))
    assert space_id not in server.api.rooms
    assert noted(server) == []


# -- what Synapse has in memory -------------------------------------------------


def read_again(server: Server) -> list[str]:
    forgotten: list[str] = server.api._hs.datastores.main.forgotten
    return forgotten


def test_the_event_that_followed_is_read_again() -> None:
    """Synapse shows with a member event what the one before it said."""
    server = start_server()
    space_id = community(server)
    knock(server, space_id)
    server.settle()
    assert read_again(server) == []
    act(server, space_id, "invite")
    invitation = server.api.room(space_id).state[MEMBER, RITA]
    server.api.remote(RITA, RITA, space_id, "join", displayname="Rita")
    server.api.remote(RITA, RITA, space_id, "join", displayname="Rita R.")
    server.settle()
    assert read_again(server) == [invitation.event_id]


def test_so_it_is_on_the_other_servers_in_the_space() -> None:
    home, other = start_server(), start_server("hs2.usir.test")
    home.api._hs.others.up["hs2.usir.test"] = other.api
    space_id = community(home)
    act(home, space_id, "invite", SAM)
    home.api.remote(SAM, SAM, space_id, "join")
    knock(home, space_id, "@tom:hs3.usir.test")
    act(home, space_id, "kick", "@tom:hs3.usir.test")
    refusal = home.api.room(space_id).state[MEMBER, "@tom:hs3.usir.test"]
    other.api.copy_rooms(home.api, [space_id])
    other.settle()
    assert read_again(other) == []
    home.settle()
    [redaction] = [e for e in home.api.room(space_id).timeline if e.type == "m.room.redaction"]
    other.api.sent(redaction)
    assert read_again(other) == [refusal.event_id]
    # A message that was deleted, or something that this server does not have, is nothing to it.
    message = other.api.message(SAM, space_id)
    other.api.redact(SAM, space_id, message.event_id)
    del other.api.stored_events[redaction.redacts]
    again = replace(redaction, event_id="$again", follows=[message.event_id])
    other.api.sent(again)
    assert read_again(other) == [refusal.event_id]


def test_what_members_delete_themselves_is_not_looked_at() -> None:
    """They do so all day, in every channel, and only the service account erases answers."""
    server = start_server()
    space_id = server.create_community("owner")
    server.settle()
    channel = channels(server, space_id)["general"]
    act(server, space_id, "invite", SAM)
    for room_id in (space_id, channel):
        server.api.remote(SAM, SAM, room_id, "join", displayname="Sam")
        server.settle()
    named = server.api.room(channel).state[MEMBER, SAM]
    server.api.remote(SAM, SAM, channel, "join", displayname="Samuel")
    server.api.redact(SAM, channel, named.event_id)
    assert read_again(server) == []


# -- the server of the applicant --------------------------------------------------


ELSEWHERE = "!space-of-hs1"
BEN = "@ben:hs2.usir.test"


def outside(server: Server, sender: str, membership: str, **content: Any) -> FakeEvent:
    creator = SERVICE if membership == "knock" else ""
    return server.api.outside(sender, BEN, ELSEWHERE, membership, creator=creator, **content)


@pytest.mark.parametrize(
    ("sender", "membership"),
    [(OWNER, "invite"), (OWNER, "leave"), (OWNER, "ban"), (BEN, "leave")],
    ids=["let in", "refused", "banned", "withdrawn"],
)
def test_the_applicants_own_server_keeps_no_answer_either(sender: str, membership: str) -> None:
    """Nobody of it is in the space, so it does not hear of what happens there."""
    server = start_server("hs2.usir.test")
    application = outside(server, BEN, "knock", reason=ANSWER)
    server.settle()
    assert application.content["reason"] == ANSWER
    outside(server, sender, membership)
    assert application.content == {"membership": "knock"}
    if membership == "invite":  # nothing else is lost with what comes after that
        kept = outside(server, BEN, "join", reason="谢谢")
        outside(server, BEN, "leave")
        assert kept.content["reason"] == "谢谢"


def test_it_keeps_the_last_answer_as_long_as_the_applicant_waits() -> None:
    server = start_server("hs2.usir.test")
    first, second = (outside(server, BEN, "knock", reason=answer) for answer in ("一", "二"))
    assert (first.content.get("reason"), second.content.get("reason")) == (None, "二")


def test_what_others_answered_is_not_for_it_to_erase() -> None:
    """In a space that somebody of it is in, the community's server sees to that."""
    home, other = start_server(), start_server("hs2.usir.test")
    space_id = community(home)
    act(home, space_id, "invite", SAM)
    home.api.remote(SAM, SAM, space_id, "join")
    other.api.copy_rooms(home.api, [space_id])
    other.settle()
    mine = other.api._membership(
        other.api.room(space_id), BEN, BEN, "knock", {"reason": ANSWER}, local=True
    )
    theirs = other.api.remote(
        "@tom:hs3.usir.test", "@tom:hs3.usir.test", space_id, "knock", reason="我"
    )
    other.api._membership(other.api.room(space_id), BEN, BEN, "leave", {}, local=True)
    other.api.remote("@tom:hs3.usir.test", "@tom:hs3.usir.test", space_id, "leave")
    assert (mine.content["reason"], theirs.content["reason"]) == (ANSWER, "我")
