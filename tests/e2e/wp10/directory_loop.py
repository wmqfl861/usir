# SPDX-License-Identifier: AGPL-3.0-only
"""The directory loop in the dev environment (AC1, AC2, AC5): list, find, edit, delist.

    tools/dev/env.sh up
    python3 tests/e2e/wp10/directory_loop.py

alice on hs1 creates a community and lists it; hs1's module tells the directory, which
pulls the listing from hs1. The community is then found through both servers' search
forwarding, follows a rename, leaves the index while its name is one the directory
cannot keep, is not taken under another server's name, and leaves the index once alice
delists it. At each step hs1 tells alice, and nobody else, what the directory answered.
Afterwards the logs of both servers hold no search
text, and the directory's log and database hold no account IDs and no addresses.
"""

import atexit
import datetime
import sys
import time

from devenv import (
    DIRECTORY,
    HS1,
    HS2,
    Results,
    compose,
    directory_said,
    login,
    logs,
    need,
    put_state,
    q,
    req,
    unique_word,
)

LISTING = "org.usir.community.listing"
results = Results()
check = results.check
started = datetime.datetime.now(datetime.UTC).strftime("%Y-%m-%dT%H:%M:%SZ")
tag = str(int(time.time()))
word = unique_word()


def search(base, token, text):
    st, res = req(base, "POST", "/_usir/client/v1/directory/search", {"v": 1, "q": text}, token)
    return st, (res.get("items", []) if st == 200 else res)


def card_of(base, token, space_id, *, present=True, tries=60):
    """The card of the community once a search finds it (or no longer finds it)."""
    cards = []
    for _ in range(tries):
        st, cards = search(base, token, word)
        mine = [c for c in cards if c.get("space_id") == space_id] if st == 200 else []
        if bool(mine) == present:
            return mine[0] if mine else None
        time.sleep(0.5)
    return None if present else cards


alice, alice_id = login(HS1, f"alice{tag}")
bob, bob_id = login(HS2, f"bob{tag}")
carol, carol_id = login(HS1, f"carol{tag}")

st, version = req(HS1, "GET", "/_usir/public/v1/version")
check("hs1's /version shows the listing feature", "listing" in version.get("features", []), version)
for name, base in (("hs1", HS1), ("hs2", HS2)):
    st, info = req(base, "GET", "/_usir/client/v1/server_info")
    check(f"{name} says it takes part in the directory", info.get("directory") is True, info)

st, created = req(
    HS1,
    "POST",
    "/_usir/client/v1/communities",
    {"v": 1, "name": "周末桌游俱乐部", "description": f"一起玩桌游 {word}", "join_mode": "open"},
    alice,
)
need("create the community", st, created)
space = created["space_id"]
time.sleep(1)
said = directory_said(HS1, alice, space, "not_listed")
check("hs1 tells alice that it is not listed yet", said == {"v": 1, "state": "not_listed"}, said)

listing = {"v": 1, "listed": True, "category": "games", "tags": ["桌游", "周末"], "lang": "zh-Hans"}
st, res = put_state(HS1, alice, space, LISTING, listing)
check("alice lists the community", st == 200, (st, res))
atexit.register(put_state, HS1, alice, space, LISTING, {"v": 1, "listed": False})

# AC1: hs1 submits, the directory pulls from hs1 and indexes the card.
card = card_of(HS1, alice, space)
check("a search through hs1 finds it", card is not None, word)
if card:
    expected = {
        "server_name": "hs1.usir.test",
        "name": "周末桌游俱乐部",
        "description": f"一起玩桌游 {word}",
        "join_mode": "open",
        "category": "games",
        "member_count": 1,  # alice; the service account does not count
    }
    check(
        "the card shows what alice set",
        all(card.get(k) == v for k, v in expected.items()),
        card,
    )
said = directory_said(HS1, alice, space, "taken")
check(
    "hs1 tells alice that the directory took it, and when",
    said.get("state") == "taken" and said.get("since_ts") == said.get("answered_ts", 0) > 0,
    said,
)
st, res = req(HS1, "GET", f"/_usir/client/v1/directory/communities/{q(space)}", token=carol)
check("and nobody else", st == 403 and res.get("errcode") == "M_FORBIDDEN", (st, res))
card2 = card_of(HS2, bob, space)
check(
    "a search through hs2 finds it too",
    card2 is not None and card2.get("server_name") == "hs1.usir.test",
    card2,
)
st, cats = req(HS1, "GET", "/_usir/client/v1/directory/categories", token=alice)
keys = [c.get("key") for c in cats.get("categories", [])] if st == 200 else []
check("hs1 forwards the categories", "games" in keys, (st, keys))
st, served = req(HS1, "GET", f"/_usir/public/v1/listing/{q(space)}")
create_event = served.get("create_event", {}) if st == 200 else {}
check(
    "hs1 serves the listing with the space's create event",
    create_event.get("type") == "m.room.create" and "room_id" not in create_event,
    (st, served.get("errcode")),
)

# An edit reaches the directory.
st, res = put_state(HS1, alice, space, "m.room.name", {"name": "周末桌游俱乐部（新）"})
check("alice renames the community", st == 200, (st, res))
renamed = None
for _ in range(60):
    renamed = card_of(HS1, alice, space)
    if renamed and renamed.get("name") == "周末桌游俱乐部（新）":
        break
    time.sleep(0.5)
check(
    "the card follows the rename",
    renamed and renamed.get("name") == "周末桌游俱乐部（新）",
    renamed,
)

# PostgreSQL keeps no U+0000: the directory refuses such a card, and takes the next one.
st, res = put_state(HS1, alice, space, "m.room.name", {"name": "周末\x00桌游"})
check("alice puts a U+0000 in the name", st == 200, (st, res))
check("the search no longer finds it", card_of(HS1, alice, space, present=False) is None, word)
said = directory_said(HS1, alice, space, "refused")
check(
    "hs1 tells alice that the directory refused it, and why",
    (said.get("state"), said.get("reason")) == ("refused", "card_invalid"),
    said,
)
st, res = put_state(HS1, alice, space, "m.room.name", {"name": "周末桌游"})
fixed = card_of(HS1, alice, space)
check("a proper name brings it back", fixed and fixed.get("name") == "周末桌游", fixed)
said = directory_said(HS1, alice, space, "taken")
check("hs1 tells alice so", said.get("state") == "taken" and "reason" not in said, said)

# AC2: anyone may submit, but the directory only uses what it pulls from the named
# server, and hs2 serves no listing for a space that is not its own.
st, res = req(
    DIRECTORY, "POST", "/v1/submit", {"v": 1, "server_name": "hs2.usir.test", "space_id": space}
)
check("a submission naming hs2 for hs1's space is answered", st in (202, 403), (st, res))
time.sleep(2)
st, cards = search(HS1, alice, word)
servers = (
    sorted(c.get("server_name") for c in cards if c.get("space_id") == space) if st == 200 else []
)
check("the space is listed once, under hs1 only", servers == ["hs1.usir.test"], servers)

# AC1: delisting removes it from the index; the listing endpoint answers 404.
st, res = put_state(HS1, alice, space, LISTING, {"v": 1, "listed": False})
check("alice delists the community", st == 200, (st, res))
check("the search no longer finds it", card_of(HS1, alice, space, present=False) is None, word)
said = directory_said(HS1, alice, space, "not_listed")
check("hs1 tells alice that the directory knows", said == {"v": 1, "state": "not_listed"}, said)
st, served = req(HS1, "GET", f"/_usir/public/v1/listing/{q(space)}")
check(
    "hs1's listing endpoint answers 404 once delisted",
    st == 404 and served.get("errcode") == "USIR_DIRECTORY_NOT_LISTED",
    (st, served.get("errcode")),
)

# AC5: no search text in Synapse's logs; no account IDs or addresses in the directory.
time.sleep(1)
for name in ("hs1", "hs2"):
    log = logs(name, started)
    check(f"{name}'s log has no search text", word not in log, "")
    check(f"{name}'s log has no module errors", "Traceback" not in log, "")
directory_log = logs("directory", started)
dump = compose(
    "exec", "-T", "directory-db", "pg_dump", "-U", "directory", "-d", "directory", "--data-only"
)
check(
    "the directory logged the listing and dropped the submission naming hs2",
    f'server_name="hs1.usir.test" space_id="{space}" before="pending" after="listed"'
    in directory_log
    and f'server_name="hs2.usir.test" space_id="{space}" before="pending" after="forgotten"'
    in directory_log,
    "",
)
check("the directory's database is the one that held the listing", space in dump, "")
for where, text in (("log", directory_log), ("database", dump)):
    names = (f"alice{tag}", f"bob{tag}", f"carol{tag}")
    leaked = [s for s in (alice_id, bob_id, carol_id, *names) if s in text]
    check(f"the directory's {where} has no account IDs", not leaked, leaked)
    check(
        f"the directory's {where} has no addresses",
        "10.231." not in text and "127.0.0.1" not in text,
        "",
    )
check(
    "the directory's log has no errors",
    " ERROR " not in directory_log and "panicked" not in directory_log,
    "",
)

sys.exit(results.finish())
