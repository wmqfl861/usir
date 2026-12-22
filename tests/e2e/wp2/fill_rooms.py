# SPDX-License-Identifier: AGPL-3.0-only
"""Joins many accounts to rooms at once, for measurements in a large community.

``harness.fill`` runs this inside a development Synapse container, with the server itself
stopped: it opens the server's database with Synapse's own code and stores the join
events in batches, some hundred a second, where joining one account after another gets
slower and slower as the rooms grow (5000 accounts in 30 channels: half a day). The
result is what the joins would have left behind: signed events in one line, each allowed
by the event before it, with their states, memberships and accounts.

    python - '{"prefix": "m", "count": 5000, "rooms": ["!..."]}' --config-path ... < fill_rooms.py

The modules are not loaded. The reconciler finds everyone in place when the server is
back, and Synapse catches up with its room statistics then.
"""

from __future__ import annotations

import json
import logging
import sys
import time
from typing import Any

from synapse.app.homeserver import SynapseHomeServer
from synapse.config.homeserver import HomeServerConfig
from synapse.events.snapshot import UnpersistedEventContext
from synapse.types import UserID, create_requester
from twisted.internet import defer, reactor

#: Events stored in one transaction.
BATCH = 250


class State(dict[tuple[str, str], str]):
    """A room's state that does not spell itself out: Synapse turns the arguments of many
    functions into text for traces that nobody records, thousands of members each time."""

    def __repr__(self) -> str:
        return f"<{len(self)} state events>"


UnpersistedEventContext.__repr__ = object.__repr__


async def make_accounts(hs: Any, prefix: str, count: int) -> list[str]:
    store = hs.get_datastores().main
    users = [f"@{prefix}{i}:{hs.hostname}" for i in range(count)]
    for i, user_id in enumerate(users):
        if await store.get_user_by_id(user_id) is None:
            await store.register_user(user_id, create_profile_with_displayname=f"成员 {i}")
    return users


async def fill(hs: Any, room_id: str, users: list[str]) -> int:
    """Join everyone who is not in the room yet; returns how many that were."""
    controllers, store = hs.get_storage_controllers(), hs.get_datastores().main
    creation = hs.get_event_creation_handler()
    state = State(await controllers.state.get_current_state_ids(room_id))
    prev = list(await store.get_prev_events_for_room(room_id))
    assert len(prev) == 1, f"{len(prev)} loose ends in the room"
    group = (await controllers.state.get_state_group_for_events(prev))[prev[0]]
    depth = (await store.get_max_depth_of(prev))[1] + 1
    create = await store.get_event(state[("m.room.create", "")])
    rules = await store.get_event(state[("m.room.join_rules", "")])
    content = {"membership": "join"}
    if rules.content["join_rule"] == "restricted":
        content["join_authorised_via_users_server"] = create.sender
    joined = set(await store.get_users_in_room(room_id))
    missing = [(i, user_id) for i, user_id in enumerate(users) if user_id not in joined]
    for start in range(0, len(missing), BATCH):
        events = []
        for i, user_id in missing[start : start + BATCH]:
            event, context = await creation.create_event(
                create_requester(UserID.from_string(user_id)),
                {
                    "type": "m.room.member",
                    "room_id": room_id,
                    "sender": user_id,
                    "state_key": user_id,
                    "content": {**content, "displayname": f"成员 {i}"},
                },
                prev_event_ids=prev,
                depth=depth,
                state_map=State(state),
                for_batch=True,
                require_consent=False,
            )
            events.append((event, context))
            prev, depth = [event.event_id], depth + 1
            state[("m.room.member", user_id)] = event.event_id
        stored = await UnpersistedEventContext.batch_persist_unpersisted_contexts(
            events, room_id, group, hs.get_datastores().state
        )
        group = stored[-1][1].state_group
        await controllers.persistence.persist_events(stored)
    return len(missing)


async def run(hs: Any, job: dict[str, Any]) -> None:
    began = time.monotonic()
    users = await make_accounts(hs, job["prefix"], job["count"])
    print(json.dumps({"accounts_s": round(time.monotonic() - began, 1)}), flush=True)
    store = hs.get_datastores().main
    for room_id in job["rooms"]:
        began = time.monotonic()
        joined = await fill(hs, room_id, users)
        took = round(time.monotonic() - began, 1)
        print(json.dumps({"joined": joined, "seconds": took}), flush=True)
    # Nobody on another server is in the rooms: nothing to send when the server is back.
    await store.update_federation_out_pos("events", store.get_room_max_stream_ordering())


def main() -> None:
    logging.basicConfig(level=logging.WARNING)
    job = json.loads(sys.argv[1])
    config = HomeServerConfig.load_config("fill_rooms", sys.argv[2:])
    config.modules.loaded_modules = []
    hs = SynapseHomeServer(hostname=config.server.server_name, config=config)
    hs.setup()
    failed = []

    async def task() -> None:
        try:
            await run(hs, job)
        except Exception:
            logging.exception("could not fill the rooms")
            failed.append(True)
        reactor.stop()

    hs.get_clock().call_when_running(
        lambda: defer.ensureDeferred(hs.run_as_background_process("fill_rooms", task))
    )
    reactor.run()
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
