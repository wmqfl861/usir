# SPDX-License-Identifier: AGPL-3.0-only
"""writer.py WORK DOMAIN: Bob writes to Alice every two seconds, tries again what was refused,
and in the end Alice has to have all of it, once."""
import json, ssl, sys, time, urllib.error, urllib.parse, urllib.request
from pathlib import Path

work, domain = Path(sys.argv[1]), sys.argv[2]
state = json.loads((work / "clients.json").read_text())
began = time.monotonic()
opener = urllib.request.build_opener(urllib.request.ProxyHandler({}), urllib.request.HTTPSHandler(context=ssl.create_default_context(cafile=str(work / "ca.crt"))))
q = lambda v: urllib.parse.quote(v, safe="")


def call(method, path, body, who, patience=20):
    data = None if body is None else json.dumps(body).encode()
    request = urllib.request.Request(f"https://{domain}{path}", data=data, method=method, headers={"Authorization": f"Bearer {state[who]['access_token']}", "Content-Type": "application/json"})
    try:
        with opener.open(request, timeout=patience) as answer:
            return 200, json.loads(answer.read())
    except urllib.error.HTTPError as e:
        return e.code, e.read()[:200]
    except (OSError, ValueError) as e:
        return type(e).__name__, str(e)[:100]


def say(*what):
    print(f"{time.monotonic() - began:5.0f} ", *what, flush=True)


sent, last, n, tries = [], None, 0, 0
while not (work / "stop").exists():
    text = f"text {n}"
    code, answer = call("PUT", f"/_matrix/client/v3/rooms/{q(state['room'])}/send/m.room.encrypted/{q(text)}", {"algorithm": "m.megolm.v1.aes-sha2", "ciphertext": text}, "bob")
    if code != last:
        say(f"{last} -> {code}", "" if code == 200 else answer)
        last = code
    tries += 1
    if code == 200:
        sent.append(answer["event_id"]); n += 1
        (work / "state").write_text("ok\n")
    else:
        (work / "state").write_text(f"{code}\n")
    time.sleep(2)
got, since = [], state["alice"]["since"]
while True:
    code, answer = call("GET", f"/_matrix/client/v3/sync?timeout=0&since={q(since)}&filter=" + q(json.dumps({"room": {"timeline": {"limit": 1000}}})), None, "alice", 60)
    if code != 200:
        say("sync", code, answer); time.sleep(3); continue
    events = answer.get("rooms", {}).get("join", {}).get(state["room"], {}).get("timeline", {})
    if events.get("limited"):
        say("the sync is limited")
    got += [e["event_id"] for e in events.get("events", []) if e["type"] == "m.room.encrypted"]
    if answer["next_batch"] == since or not events:
        break
    since = answer["next_batch"]
say(f"{len(sent)} texts in {tries} tries; Alice has {len(got)}, lacks {len(set(sent) - set(got))}, more {len(got) - len(set(got))}, others {len(set(got) - set(sent))}, same order {got == sent}")
