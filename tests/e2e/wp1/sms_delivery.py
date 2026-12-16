#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Verification 13: how many SMS codes reach their phone within 60 seconds.

The pass mark (requirements, verification table, confirmed by Ak): at least 90 % of the
codes sent to mainland China numbers arrive within 60 s. Fallback: guide mainland users
to email or a key identity instead. docs/verification/13-sms-mainland.md has the method
and the results.

Two steps, so that sending and counting can be checked apart:

``send`` asks the server for a code for every number of a list, the way the app does:
``POST /_usir/client/v1/auth/challenge`` for the method phone, the puzzle solved,
``POST /_usir/client/v1/auth/phone/start``. Round after round, ``--gap`` seconds apart,
it writes one JSON line per request: the label of the number, the round, when the
request left (this machine's clock, UTC milliseconds) and what the server answered.

``report`` matches the arrivals to the requests and prints, per number, per carrier and
for all: codes sent, arrived, arrived within 60 s with its 95 % interval (Wilson), the
median and the 90th percentile of the delay, and whether the pass mark is met. An
arrival belongs to the latest request to the same number before it; two arrivals for
one request are listed as unmatched. So an SMS later than the gap between two rounds
would count for the next request: keep the gap long (720 s by default), and the report
names every request whose answer came while the request before it had none, which is
how such a late SMS would show. Arrivals come from either

- ``--fake URL``: the SMS stand-in of the development environment
  (server/deploy/dev/fakes/fakes.py), which keeps each message with the time it came;
  for trying the whole chain without a provider; or
- ``--arrivals FILE``: a CSV ``label,received_at`` with the time each code reached the
  phone, ISO 8601 with a time zone or UTC milliseconds, one line per SMS: noted by the
  testers, or taken from the provider's delivery reports.

The numbers are in a local CSV ``label,number`` (``t01-移动-北京,+86...``) that never
goes into the repository or into the output: everything written uses the labels. The
label's second part, between the first and the second ``-``, is the carrier.

The server's limits apply. Per number: one SMS a minute, five an hour, ten a day, so
``--gap`` is at least 60 s, more than five rounds need ``--gap`` of 720 s or more, and
there are at most ten rounds a day. For the test the operator raises the per-address,
per-country and daily limits of the server, which by default stop one machine after
ten codes an hour (``usir-admin config set auth.code_sends_per_address_per_hour=1000
auth.sms_country_per_hour=1000 auth.sms_daily_budget=1000``), and sets them back after.

Puzzles: with ``--pow-helper`` (the development environment's ``/_fake/pow``) the
stand-in solves them; otherwise this script solves them with the module's own code,
which needs PyNaCl (``pip install pynacl``).

Usage::

    python3 tests/e2e/wp1/sms_delivery.py send --server https://hs1.example.org \\
        --numbers ~/numbers.csv --rounds 5 --gap 720 --out run.jsonl
    python3 tests/e2e/wp1/sms_delivery.py report --sent run.jsonl --arrivals arrivals.csv

    # In the development environment, with auth.sms pointing at the stand-in:
    python3 tests/e2e/wp1/sms_delivery.py send --server http://127.0.0.1:8008 \\
        --numbers numbers.csv --rounds 2 --gap 61 --out run.jsonl \\
        --pow-helper http://127.0.0.1:8090/_fake/pow
    python3 tests/e2e/wp1/sms_delivery.py report --sent run.jsonl \\
        --numbers numbers.csv --fake http://127.0.0.1:8090 --strict

The pass mark counts only the codes the server sent: a request it refused, a limit used
up for one, is no SMS that failed to arrive, and the report lists it apart. A self-test
against the stand-in wants more, and ``--strict`` exits 1 unless every request was
accepted, every code arrived within 60 s and every arrival belongs to a request.
"""

from __future__ import annotations

import argparse
import bisect
import csv
import itertools
import json
import math
import ssl
import statistics
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from collections.abc import Iterable
from dataclasses import dataclass, field
from datetime import datetime
from pathlib import Path
from typing import Any

REPO = Path(__file__).resolve().parents[3]
AUTH = "/_usir/client/v1/auth"
PASS_SHARE = 0.90
WINDOW_MS = 60_000
#: The server's limits per number (usir_synapse/auth/service.py).
MIN_GAP_S = 60
PER_HOUR = 5
PER_DAY = 10
#: Requests per client address: puzzles and code requests, one every two seconds each.
REQUEST_SPACING_S = 2.5
#: The z of a 95 % interval.
Z95 = 1.959964


# -- numbers -----------------------------------------------------------------------------


@dataclass(frozen=True)
class Target:
    label: str
    number: str

    @property
    def carrier(self) -> str:
        parts = self.label.split("-")
        return parts[1] if len(parts) >= 3 and parts[1] else "?"


def read_numbers(path: Path) -> list[Target]:
    targets: list[Target] = []
    with path.open(encoding="utf-8", newline="") as fh:
        for row in csv.reader(fh):
            if not row or not row[0].strip() or row[0].lstrip().startswith("#"):
                continue
            if len(row) != 2:
                raise SystemExit(f"{path}: every line is label,number")
            label, number = row[0].strip(), row[1].strip()
            if not number.startswith("+") or not number[1:].isdigit():
                raise SystemExit(f"{path}: the number of {label} is not in E.164 form")
            targets.append(Target(label, number))
    labels = [t.label for t in targets]
    if len(set(labels)) != len(labels):
        raise SystemExit(f"{path}: labels must be unique")
    if len({t.number for t in targets}) != len(targets):
        raise SystemExit(f"{path}: a number is listed twice")
    if not targets:
        raise SystemExit(f"{path}: no numbers")
    return targets


# -- HTTP --------------------------------------------------------------------------------


@dataclass
class Http:
    context: ssl.SSLContext | None = None

    def call(self, method: str, url: str, body: Any = None) -> tuple[int, Any]:
        if not url.startswith(("https://", "http://")):
            raise SystemExit(f"{url}: not an http or https URL")
        data = None if body is None else json.dumps(body).encode("utf-8")
        request = urllib.request.Request(url, data=data, method=method)  # noqa: S310
        if data is not None:
            request.add_header("Content-Type", "application/json")
        try:
            opened = urllib.request.urlopen(request, timeout=30, context=self.context)  # noqa: S310
            with opened as response:
                raw = response.read()
                status = response.status
        except urllib.error.HTTPError as e:
            raw, status = e.read(), e.code
        try:
            return status, json.loads(raw) if raw else None
        except ValueError:
            return status, None


def solve_locally(params: dict[str, Any]) -> str:
    """The module's own solver (needs PyNaCl)."""
    sys.path.insert(0, str(REPO / "server" / "synapse-modules"))
    try:
        from usir_synapse.auth.pow import PowParams, solve
        from usir_synapse.common.signing import b64url, b64url_decode
    except ImportError as e:
        raise SystemExit(f"cannot solve puzzles here ({e}): pip install pynacl") from None
    solution = solve(
        b64url_decode(params["salt"]),
        PowParams(params["memory_kib"], params["iterations"], params["difficulty"]),
    )
    return b64url(solution)


# -- send ----------------------------------------------------------------------------------


def now_ms() -> int:
    return time.time_ns() // 1_000_000


def request_code(http: Http, server: str, target: Target, helper: str | None) -> dict[str, Any]:
    status, puzzle = http.call("POST", f"{server}{AUTH}/challenge", {"v": 1, "method": "phone"})
    if status != 200:
        return {"status": status, "errcode": _errcode(puzzle), "step": "challenge"}
    params = puzzle["params"]
    if helper is not None:
        helped, answer = http.call("POST", helper, params)
        if helped != 200:
            raise SystemExit(f"the puzzle helper answered {helped}")
        solution = answer["solution"]
    else:
        solution = solve_locally(params)
    body = {
        "v": 1,
        "address": target.number,
        "challenge": {"challenge_id": puzzle["challenge_id"], "solution": solution},
    }
    sent_ms = now_ms()
    status, answer = http.call("POST", f"{server}{AUTH}/phone/start", body)
    record: dict[str, Any] = {"status": status, "sent_ms": sent_ms, "answer_ms": now_ms()}
    if status != 200:
        record["errcode"] = _errcode(answer)
        if isinstance(answer, dict) and "retry_in_ms" in answer:
            record["retry_in_ms"] = answer["retry_in_ms"]
    return record


def _errcode(answer: Any) -> str | None:
    return answer.get("errcode") if isinstance(answer, dict) else None


def check_schedule(rounds: int, gap_s: float) -> None:
    if gap_s < MIN_GAP_S:
        raise SystemExit(f"--gap must be at least {MIN_GAP_S} s: one SMS a minute per number")
    if rounds > PER_DAY:
        raise SystemExit(f"at most {PER_DAY} rounds: the server sends ten SMS a day per number")
    if rounds > PER_HOUR and gap_s < 3600 / PER_HOUR:
        raise SystemExit(
            f"more than {PER_HOUR} rounds need --gap {3600 // PER_HOUR} or more:"
            f" the server sends {PER_HOUR} SMS an hour per number"
        )


def send(args: argparse.Namespace) -> int:
    targets = read_numbers(args.numbers)
    check_schedule(args.rounds, args.gap)
    if len(targets) * REQUEST_SPACING_S > args.gap:
        raise SystemExit(
            f"{len(targets)} numbers take {len(targets) * REQUEST_SPACING_S:.0f} s a round:"
            " make --gap longer"
        )
    http = Http(ssl.create_default_context(cafile=args.ca) if args.ca else None)
    server = args.server.rstrip("/")
    with args.out.open("a", encoding="utf-8") as out:
        for round_no in range(1, args.rounds + 1):
            started = time.monotonic()
            for target in targets:
                record = request_code(http, server, target, args.pow_helper)
                line = {"label": target.label, "round": round_no, **record}
                out.write(json.dumps(line, ensure_ascii=False) + "\n")
                out.flush()
                result = "ok" if record["status"] == 200 else record.get("errcode")
                print(f"round {round_no} {target.label}: {result}", flush=True)
                time.sleep(REQUEST_SPACING_S)
            if round_no < args.rounds:
                time.sleep(max(0.0, args.gap - (time.monotonic() - started)))
    return 0


# -- report ----------------------------------------------------------------------------


@dataclass
class Outcome:
    label: str
    sent_ms: int
    delay_ms: int | None = None


@dataclass
class Group:
    name: str
    outcomes: list[Outcome] = field(default_factory=list)

    @property
    def sent(self) -> int:
        return len(self.outcomes)

    @property
    def delays(self) -> list[int]:
        return sorted(o.delay_ms for o in self.outcomes if o.delay_ms is not None)

    @property
    def on_time(self) -> int:
        return sum(1 for d in self.delays if d <= WINDOW_MS)


def wilson(hits: int, n: int) -> tuple[float, float]:
    """The 95 % Wilson score interval of hits/n."""
    if n == 0:
        return 0.0, 1.0
    p = hits / n
    denominator = 1 + Z95**2 / n
    centre = (p + Z95**2 / (2 * n)) / denominator
    half = Z95 * math.sqrt(p * (1 - p) / n + Z95**2 / (4 * n * n)) / denominator
    return max(0.0, centre - half), min(1.0, centre + half)


def percentile(sorted_values: list[int], q: float) -> int | None:
    if not sorted_values:
        return None
    index = max(0, math.ceil(q * len(sorted_values)) - 1)
    return sorted_values[index]


def parse_time(text: str) -> int:
    text = text.strip()
    if text.isdigit():
        return int(text)
    moment = datetime.fromisoformat(text.replace("Z", "+00:00"))
    if moment.tzinfo is None:
        raise SystemExit(f"{text}: give the time zone, such as +08:00")
    return int(moment.timestamp() * 1000)


def read_sent(path: Path) -> tuple[list[dict[str, Any]], list[dict[str, Any]]]:
    sent, refused = [], []
    with path.open(encoding="utf-8") as fh:
        for line in fh:
            if line.strip():
                record = json.loads(line)
                (sent if record["status"] == 200 else refused).append(record)
    return sent, refused


def arrivals_from_csv(path: Path) -> list[tuple[str, int]]:
    arrivals = []
    with path.open(encoding="utf-8", newline="") as fh:
        for row in csv.reader(fh):
            if not row or not row[0].strip() or row[0].lstrip().startswith("#"):
                continue
            if row[0].strip() == "label":
                continue
            arrivals.append((row[0].strip(), parse_time(row[1])))
    return arrivals


def arrivals_from_fake(http: Http, fake: str, targets: list[Target]) -> list[tuple[str, int]]:
    label_of = {t.number: t.label for t in targets}
    status, answer = http.call("GET", f"{fake.rstrip('/')}/_fake/sms")
    if status != 200:
        raise SystemExit(f"the stand-in answered {status}")
    return [
        (label_of[m["to"]], int(m["received_ts"]))
        for m in answer["messages"]
        if m["to"] in label_of
    ]


def match(
    sent: list[dict[str, Any]], arrivals: Iterable[tuple[str, int]]
) -> tuple[list[Outcome], list[tuple[str, int]]]:
    """Each arrival to the latest request to its number before it; the rest unmatched."""
    by_label: dict[str, list[Outcome]] = {}
    for record in sorted(sent, key=lambda r: r["sent_ms"]):
        by_label.setdefault(record["label"], []).append(Outcome(record["label"], record["sent_ms"]))
    unmatched = []
    for label, received_ms in sorted(arrivals, key=lambda a: a[1]):
        outcomes = by_label.get(label, [])
        index = bisect.bisect_right([o.sent_ms for o in outcomes], received_ms) - 1
        if index < 0 or outcomes[index].delay_ms is not None:
            unmatched.append((label, received_ms))
            continue
        outcomes[index].delay_ms = received_ms - outcomes[index].sent_ms
    return [o for outcomes in by_label.values() for o in outcomes], unmatched


def possibly_late(outcomes: list[Outcome]) -> list[Outcome]:
    """Requests whose arrival might be the late SMS of the request before them."""
    by_label: dict[str, list[Outcome]] = {}
    for outcome in sorted(outcomes, key=lambda o: o.sent_ms):
        by_label.setdefault(outcome.label, []).append(outcome)
    return [
        current
        for series in by_label.values()
        for previous, current in itertools.pairwise(series)
        if previous.delay_ms is None and current.delay_ms is not None
    ]


def summarize(group: Group) -> dict[str, Any]:
    low, high = wilson(group.on_time, group.sent)
    delays = group.delays
    return {
        "name": group.name,
        "sent": group.sent,
        "arrived": len(delays),
        "within_60s": group.on_time,
        "share_within_60s": group.on_time / group.sent if group.sent else None,
        "interval_95": [low, high],
        "median_delay_ms": int(statistics.median(delays)) if delays else None,
        "p90_delay_ms": percentile(delays, 0.9),
    }


def _row(summary: dict[str, Any]) -> str:
    share = summary["share_within_60s"]
    low, high = summary["interval_95"]

    def seconds(ms: int | None) -> str:
        return "-" if ms is None else f"{ms / 1000:.1f}"

    return (
        f"{summary['name']:<24} {summary['sent']:>5} {summary['arrived']:>5}"
        f" {summary['within_60s']:>5} {'-' if share is None else f'{share:.1%}':>7}"
        f"  {low:.1%}-{high:.1%}  {seconds(summary['median_delay_ms']):>6}"
        f" {seconds(summary['p90_delay_ms']):>6}"
    )


def report(args: argparse.Namespace) -> int:
    sent, refused = read_sent(args.sent)
    if not sent:
        raise SystemExit("no code was sent: nothing to count")
    http = Http(None)
    if args.fake:
        if args.numbers is None:
            raise SystemExit("--fake needs --numbers, to turn numbers into labels")
        arrivals = arrivals_from_fake(http, args.fake, read_numbers(args.numbers))
    elif args.arrivals:
        arrivals = arrivals_from_csv(args.arrivals)
    else:
        raise SystemExit("give --fake or --arrivals")
    sent_rounds = {(r["label"], r["sent_ms"]): r["round"] for r in sent}
    first = min(r["sent_ms"] for r in sent)
    arrivals = [a for a in arrivals if a[1] >= first]
    outcomes, unmatched = match(sent, arrivals)
    labels: dict[str, Group] = {}
    carriers: dict[str, Group] = {}
    total = Group("全部")
    for outcome in outcomes:
        labels.setdefault(outcome.label, Group(outcome.label)).outcomes.append(outcome)
        carrier = Target(outcome.label, "").carrier
        carriers.setdefault(carrier, Group(f"运营商 {carrier}")).outcomes.append(outcome)
        total.outcomes.append(outcome)
    summaries = {
        "labels": [summarize(g) for g in sorted(labels.values(), key=lambda g: g.name)],
        "carriers": [summarize(g) for g in sorted(carriers.values(), key=lambda g: g.name)],
        "total": summarize(total),
    }
    share = summaries["total"]["share_within_60s"]
    passed = share is not None and share >= PASS_SHARE
    refusals: dict[str, int] = {}
    for record in refused:
        key = str(record.get("errcode") or record["status"])
        refusals[key] = refusals.get(key, 0) + 1
    heading = f"{'':<24} {'发出':>5} {'到达':>5} {'60秒内':>5} {'比例':>7}"
    print(heading + "  95% 区间      中位 秒  90% 秒")
    for summary in summaries["labels"] + summaries["carriers"] + [summaries["total"]]:
        print(_row(summary))
    if refused:
        print(
            "服务器拒绝的请求（不计入发出）：" + "，".join(f"{k} {v}" for k, v in refusals.items())
        )
    if unmatched:
        print(f"对不上请求的到达：{len(unmatched)} 条（同一个请求到了两条，或者到达早于请求）")
    doubtful = possibly_late(outcomes)
    if doubtful:
        names = "、".join(f"{o.label} 第 {sent_rounds[o.label, o.sent_ms]} 轮" for o in doubtful)
        print(f"可能是上一轮迟到的短信（上一轮没有到达）：{names}。轮与轮的间隔要更长")
    verdict = "通过" if passed else "未通过"
    print(f"门槛：60 秒内到达不低于 {PASS_SHARE:.0%}。结果：{verdict}")
    problems = strict_problems(refused, unmatched, summaries["total"])
    if args.strict and problems:
        print("严格模式不通过：" + "；".join(problems))
    if args.json:
        result = {
            **summaries,
            "refused": refusals,
            "unmatched": len(unmatched),
            "possibly_late": len(doubtful),
            "pass_share": PASS_SHARE,
            "passed": passed,
            "strict_problems": problems,
        }
        args.json.write_text(json.dumps(result, ensure_ascii=False, indent=2) + "\n", "utf-8")
    if args.strict and problems:
        return 1
    return 0 if passed else 1


def strict_problems(
    refused: list[dict[str, Any]], unmatched: list[tuple[str, int]], total: dict[str, Any]
) -> list[str]:
    """Why a self-test against the stand-in fails, where every code must arrive at once.

    The pass mark counts only the codes the server sent: a request it refused (a limit
    used up, for one) is no SMS that failed to arrive. A self-test wants every request
    accepted and every code there within 60 s.
    """
    problems = []
    if refused:
        problems.append(f"服务器拒绝了 {len(refused)} 个请求")
    late = total["sent"] - total["within_60s"]
    if late:
        problems.append(f"{late} 条没有在 60 秒内到达")
    if unmatched:
        problems.append(f"{len(unmatched)} 条到达对不上请求")
    return problems


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    commands = parser.add_subparsers(dest="command", required=True)
    s = commands.add_parser("send", help="ask the server for codes, round after round")
    s.add_argument("--server", required=True, help="the server's base URL")
    s.add_argument("--numbers", type=Path, required=True, help="CSV label,number")
    s.add_argument("--rounds", type=int, default=5)
    s.add_argument("--gap", type=float, default=720, help="seconds between rounds")
    s.add_argument("--out", type=Path, required=True, help="JSON lines, appended")
    s.add_argument("--pow-helper", help="URL that solves puzzles (the dev stand-in)")
    s.add_argument("--ca", help="CA bundle for a test server's certificate")
    r = commands.add_parser("report", help="match arrivals to the requests and count")
    r.add_argument("--sent", type=Path, required=True, help="the output of send")
    r.add_argument("--arrivals", type=Path, help="CSV label,received_at")
    r.add_argument("--fake", help="base URL of the SMS stand-in")
    r.add_argument("--numbers", type=Path, help="CSV label,number (with --fake)")
    r.add_argument("--json", type=Path, help="also write the tables as JSON")
    r.add_argument(
        "--strict",
        action="store_true",
        help="exit 1 unless every request was accepted, every code arrived within 60 s"
        " and every arrival belongs to a request (self-tests against the stand-in)",
    )
    args = parser.parse_args(argv)
    return send(args) if args.command == "send" else report(args)


if __name__ == "__main__":
    sys.exit(main())
