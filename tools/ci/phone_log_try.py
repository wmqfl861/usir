# SPDX-License-Identifier: AGPL-3.0-only
"""A try: how much a phone says in a whole run, and who says it."""
import collections
import re
import sys

LINE = re.compile(r"(\d\d-\d\d \d\d:\d\d:\d\d\.\d{3}) +(\d+) +(\d+) ([VDIWEFS]) (.*?) *: ?(.*)")
lines = [m for m in map(LINE.match, sys.stdin.read().splitlines()) if m]
print("lines", len(lines), "from", lines[0][1], "to", lines[-1][1])
print("levels", collections.Counter(m[4] for m in lines).most_common())
ours = {m[1] for m in (re.match(r"Start proc (\d+):org\.usir\.app", x[6]) for x in lines) if m}
print("our processes", sorted(ours), "lines", sum(m[2] in ours for m in lines))
print("ours by level", collections.Counter(m[4] for m in lines if m[2] in ours).most_common())
for title, wanted in (("ours", lambda m: m[2] in ours), ("others W and up", lambda m: m[2] not in ours and m[4] in "WEF"), ("others E and up", lambda m: m[2] not in ours and m[4] in "EF"), ("others I", lambda m: m[2] not in ours and m[4] == "I")):
    print("==", title)
    for (level, tag), n in collections.Counter((m[4], m[5]) for m in lines if wanted(m)).most_common(45):
        print(f"{n:7} {level} {tag}")
start = next((i for i, m in enumerate(lines) if "Camera" in m[5] and m[2] in ours), None)
if start is not None:
    first = lines[start][1]
    print("== the camera, from", first)
    shown = 0
    for m in lines[max(0, start - 200):]:
        if m[4] in "VD" and m[2] not in ours:
            continue
        print(m[0][:230])
        shown += 1
        if shown > 2500:
            break
