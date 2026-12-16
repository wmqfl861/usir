# SPDX-License-Identifier: AGPL-3.0-only
"""Generates create_events.json: space create events and the room IDs Synapse derives.

The directory recomputes room IDs from create events (room version 12). These
fixtures pin its implementation to Synapse's: every case was turned into an
event by Synapse itself, and `room_id` is what Synapse reports for it.

Run with the Synapse version of server/synapse-modules/requirements-dev.txt:

    python3 server/directory/tests/fixtures/generate_create_events.py
"""

import json
import pathlib

import synapse
from synapse.api.room_versions import KNOWN_ROOM_VERSIONS
from synapse.events import make_event_from_dict

OUT = pathlib.Path(__file__).with_name("create_events.json")


def base(sender: str, **content: object) -> dict:
    return {
        "auth_events": [],
        "prev_events": [],
        "type": "m.room.create",
        "state_key": "",
        "sender": sender,
        "content": {"room_version": "12", "type": "m.space", **content},
        "depth": 1,
        "origin_server_ts": 1765900000000,
        "hashes": {"sha256": "NAsrkOYSr2kF4X3ESi1Ea5oOFw4pR3GYtMeXEoqgbtg"},
        "signatures": {"hs1.usir.test": {"ed25519:a_abcd": "c2lnbmF0dXJl"}},
    }


CASES = [
    ("plain", "hs1.usir.test", base("@usir-service:hs1.usir.test")),
    (
        "unsigned-and-origin-are-dropped",
        "hs1.usir.test",
        {**base("@usir-service:hs1.usir.test"), "unsigned": {"age_ts": 1}, "origin": "x"},
    ),
    (
        "unicode-content",
        "hs2.usir.test",
        base("@usir-service:hs2.usir.test", **{"org.usir.note": "中文 😀  "}),
    ),
    (
        "port-in-server-name",
        "hs1.usir.test:8448",
        base("@usir-service:hs1.usir.test:8448", **{"m.federate": True}),
    ),
    (
        "additional-creators",
        "hs1.usir.test",
        base("@usir-service:hs1.usir.test", additional_creators=["@owner:hs1.usir.test"]),
    ),
]


def main() -> None:
    version = KNOWN_ROOM_VERSIONS["12"]
    cases = []
    for case_id, server_name, event in CASES:
        built = make_event_from_dict(dict(event), version)
        cases.append(
            {
                "id": case_id,
                "server_name": server_name,
                "event": event,
                "room_id": built.room_id,
            }
        )
    doc = {
        "generated_by": "server/directory/tests/fixtures/generate_create_events.py",
        "synapse_version": synapse.__version__,
        "cases": cases,
    }
    OUT.write_text(json.dumps(doc, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
