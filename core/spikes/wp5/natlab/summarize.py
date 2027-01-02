#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Sums up the results of lab.sh as a Markdown table, one row per case.

    summarize.py results/*.jsonl

Shares are of all trials of a case. Times are in milliseconds: the median
and, after a slash, the 90th percentile (nearest rank). The signaling
round trip is from the offer to the answer; candidate gathering from the
answer to the last local candidate, over the trials where gathering
finished before the channel was up; connectivity and handshake from the
answer to the channel; the total from the offer to the channel.
"""

import json
import math
import sys
from collections import defaultdict


def percentile(values: list[int], share: float) -> int:
    ordered = sorted(values)
    return ordered[max(0, math.ceil(share * len(ordered)) - 1)]


def spread(values: list[int]) -> str:
    if not values:
        return "–"
    return f"{percentile(values, 0.5)} / {percentile(values, 0.9)}"


def share(count: int, total: int) -> str:
    return f"{count}/{total}"


def main() -> None:
    cases: dict[str, list[dict]] = defaultdict(list)
    for path in sys.argv[1:]:
        with open(path) as handle:
            for line in handle:
                if line.strip():
                    record = json.loads(line)
                    cases[record["case"]].append(record)
    print("| 情形 | 次数 | 连上 | 直连 | 3 秒内连上 | 牵线往返 | 收集候选 | 连通和握手 | 共计 | 最慢 |")
    print("| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |")
    for case, records in cases.items():
        total = len(records)
        up = [r for r in records if r["connected_ms"] is not None and r["echo"]]
        direct = [r for r in up if r["kind"] == "Direct"]
        in_budget = [r for r in up if r["connected_ms"] <= 3000]
        answered = [r["answered_ms"] for r in records if r["answered_ms"] is not None]
        gathering = [
            r["gathered_ms"] - r["answered_ms"]
            for r in records
            if r["gathered_ms"] is not None and r["answered_ms"] is not None
        ]
        connected = [r["connected_ms"] for r in up]
        handshake = [r["connected_ms"] - r["answered_ms"] for r in up if r["answered_ms"] is not None]
        gathered_note = "" if len(gathering) == total else f"（{len(gathering)} 次收集完）"
        print(
            f"| `{case}` | {total} | {share(len(up), total)} | {share(len(direct), total)} "
            f"| {share(len(in_budget), total)} | {spread(answered)} | {spread(gathering)}{gathered_note} "
            f"| {spread(handshake)} | {spread(connected)} | {max(connected) if connected else '–'} |"
        )
    differing = sum(
        r["kind"] != r["their_kind"] for records in cases.values() for r in records if r.get("their_kind")
    )
    if differing:
        print(f"\n两端说的路不一样：{differing} 次")
    errors = defaultdict(int)
    for records in cases.values():
        for record in records:
            if record["error"]:
                errors[record["error"]] += 1
    for error, count in sorted(errors.items()):
        print(f"\n没连上 {count} 次：{error}")


if __name__ == "__main__":
    main()
