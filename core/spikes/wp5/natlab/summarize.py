#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Sums up the results of lab.sh as Markdown tables, one row per case.

    summarize.py results/*.jsonl
    summarize.py --before results/old/*.jsonl --after results/new/*.jsonl

Shares are of all trials of a case. Times are in milliseconds: the median
and, after a slash, the 90th percentile (nearest rank). The signaling
round trip is from the offer to the answer; candidate gathering from the
answer to the last local candidate, over the trials where gathering
finished before the channel was up; connectivity and handshake from the
answer to the channel; the total from the offer to the channel; the first
frame there and back, and a file with FILE_KB, from the open channel on.

The results of `lab.sh chats` get tables of their own: how long a message
took from one phone to the other, over all runs of a case, and how long a
file did, with how much of the files went to the server and came from there.
With two sets of results, every cell has the value of both.
"""

import argparse
import json
import math
from collections import defaultdict
from collections.abc import Callable

Records = list[dict]


def percentile(values: list[int], share: float) -> int:
    ordered = sorted(values)
    return ordered[max(0, math.ceil(share * len(ordered)) - 1)]


def spread(values: list[int]) -> str:
    if not values:
        return "–"
    return f"{percentile(values, 0.5)} / {percentile(values, 0.9)}"


def slowest(values: list[int]) -> str:
    return str(max(values)) if values else "–"


def up(records: Records) -> Records:
    return [r for r in records if r["connected_ms"] is not None and r["echo"]]


def share(records: Records, counts: Callable[[dict], bool]) -> str:
    return f"{sum(counts(r) for r in up(records))}/{len(records)}"


def answered(records: Records) -> str:
    return spread([r["answered_ms"] for r in records if r["answered_ms"] is not None])


def gathering(records: Records) -> str:
    done = [
        r["gathered_ms"] - r["answered_ms"]
        for r in records
        if r["gathered_ms"] is not None and r["answered_ms"] is not None
    ]
    return spread(done) + ("" if len(done) == len(records) else f"（{len(done)} 次收集完）")


def handshake(records: Records) -> str:
    return spread([r["connected_ms"] - r["answered_ms"] for r in up(records) if r["answered_ms"] is not None])


def total(records: Records) -> list[int]:
    return [r["connected_ms"] for r in up(records)]


def optional(field: str) -> Callable[[Records], str]:
    """A time that older results, or most of them, do not have."""
    return lambda records: spread([r[field] for r in records if r.get(field) is not None])


CONNECTING: dict[str, Callable[[Records], str]] = {
    "次数": lambda records: str(len(records)),
    "连上": lambda records: share(records, lambda r: True),
    "直连": lambda records: share(records, lambda r: r["kind"] == "Direct"),
    "3 秒内连上": lambda records: share(records, lambda r: r["connected_ms"] <= 3000),
    "牵线往返": answered,
    "收集候选": gathering,
    "连通和握手": handshake,
    "共计": lambda records: spread(total(records)),
    "最慢": lambda records: slowest(total(records)),
    "第一帧来回": optional("echo_ms"),
    "传文件": optional("file_ms"),
}


def took(records: Records) -> list[int]:
    return [r["took_ms"] for r in records if r["took_ms"] is not None]


def came(records: Records, path: str) -> str:
    """How many messages went this way and no other."""
    return str(sum(r["paths"] == [path] for r in records))


CHATS: dict[str, Callable[[Records], str]] = {
    "条数": lambda records: str(len(records)),
    "没有到": lambda records: str(len(records) - len(took(records))),
    "用时": lambda records: spread(took(records)),
    "最慢": lambda records: slowest(took(records)),
    "超过 3 秒": lambda records: str(sum(t > 3000 for t in took(records))),
    "只经直连": lambda records: came(records, "direct"),
    "只经中继": lambda records: came(records, "relayed"),
    "只经服务器": lambda records: came(records, "server"),
    "不止一条路": lambda records: str(sum(len(r["paths"]) > 1 for r in records)),
}


def arrived(records: Records) -> list[int]:
    return [r["file_ms"] for r in records if r["file_ms"] is not None]


def part(field: str) -> Callable[[Records], str]:
    """How much went one way of the server, of all that the files have."""
    return lambda records: f"{sum(r[field] for r in records) / sum(r['file_kb'] for r in records):.0%}"


FILES: dict[str, Callable[[Records], str]] = {
    "文件": lambda records: str(len(records)),
    "没有到": lambda records: str(len(records) - len(arrived(records))),
    "用时": lambda records: spread(arrived(records)),
    "最慢": lambda records: slowest(arrived(records)),
    "从服务器来的": lambda records: str(sum(r["came_from"] == "server" for r in records)),
    "往服务器传了": part("up_kb"),
    "从服务器取了": part("down_kb"),
}


def read(paths: list[str]) -> tuple[dict[str, Records], dict[str, Records], dict[str, Records]]:
    """The trials of connecting, the messages of the chats and their files, by case."""
    connecting, chats, files = defaultdict(list), defaultdict(list), defaultdict(list)
    for path in paths:
        with open(path) as handle:
            for line in handle:
                record = json.loads(line)
                if "connected_ms" in record:
                    connecting[record["case"]].append(record)
                elif "took_ms" in record:
                    chats[record["case"]].append(record)
                elif "file_ms" in record:
                    files[record["case"]].append(record)
    return connecting, chats, files


def table(columns: dict[str, Callable[[Records], str]], sets: list[dict[str, Records]]) -> None:
    """Prints a row for each case of the last set, and only columns with something in them."""
    rows = {
        case: [[column(records[case]) for records in sets if case in records] for column in columns.values()]
        for case in sets[-1]
    }
    shown = [n for n in range(len(columns)) if any(set(row[n]) != {"–"} for row in rows.values())]
    if not shown:
        return
    print("| 情形 | " + " | ".join(list(columns)[n] for n in shown) + " |")
    print("| --- " * (len(shown) + 1) + "|")
    for case, row in rows.items():
        print(f"| `{case}` | " + " | ".join(" → ".join(row[n]) for n in shown) + " |")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("results", nargs="*")
    parser.add_argument("--before", nargs="+", default=[])
    parser.add_argument("--after", nargs="+", default=[])
    args = parser.parse_args()
    sets = [read(paths) for paths in (args.before, args.results + args.after) if paths]
    connecting, chats, files = ([found[kind] for found in sets] for kind in range(3))
    table(CONNECTING, connecting)
    table(CHATS, chats)
    table(FILES, files)
    trials = [record for cases in connecting for records in cases.values() for record in records]
    differing = sum(r["kind"] != r["their_kind"] for r in trials if r.get("their_kind"))
    if differing:
        print(f"\n两端说的路不一样：{differing} 次")
    errors: dict[str, int] = defaultdict(int)
    for record in trials:
        if record["error"]:
            errors[record["error"]] += 1
    for error, count in sorted(errors.items()):
        print(f"\n没连上 {count} 次：{error}")


if __name__ == "__main__":
    main()
