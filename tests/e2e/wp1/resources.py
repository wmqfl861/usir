#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Verification 14: the memory, storage and CPU a server needs in a large community.

Plan item 14 (WP1): limit the server to one core and 2 GB, put it in a simulated large
community, and measure memory and storage; the 5000-member run belongs in the nightly
pipeline. The result is a first set of numbers and a proposed limit on the members of
one community.

The community comes from WP2's ``tests/e2e/wp2/scale.py newchannel``, run through its
command line (its stable interface): a community on hs1 with ``--members`` members,
``--remote`` of them on hs2, then one more channel that every member joins, then the
time to send a message in it. This script

1. gives the server under test (``--target``) one core and 2 GB: its Synapse and its
   PostgreSQL share core 0, its Synapse may use 2 GB and no swap, and every other
   container of the development environment runs on the remaining cores. hs2 (the
   default) is a self-hosted server whose members join a large community elsewhere;
   hs1 is the server that hosts it;
2. runs ``scale.py`` and meanwhile samples both servers every ``--every`` seconds: the
   memory and CPU of their Synapse and PostgreSQL containers (``docker stats``) and the
   resident memory of the Synapse process, and every tenth sample the size of both
   databases;
3. afterwards restarts the server under test, waits ``--settle`` seconds and samples
   again: what a server in this community needs after a restart;
4. gives the containers all cores and memory back (unless ``--keep-limits``), writes
   every record as a JSON line to ``--out`` and prints a summary.

Usage (the standard library is enough; ``docker update`` must work)::

    USIR_DEV_LIMITS=baseline tools/dev/env.sh up
    python3 tests/e2e/wp1/resources.py --members 5000 --remote 50 --out r.jsonl
    # the same community, hs1 under test, one more channel (scale.py's --space and
    # --stamp: the summary prints both):
    python3 tests/e2e/wp1/resources.py --target hs1 --space '!…' --stamp 1234 \\
        --key new2 --out r.jsonl

Building a community of 5000 takes about an hour on four cores; ``scale.py`` can carry
on with a community that a stopped run left behind (``--space`` and ``--stamp``).
Exit status 0 when ``scale.py`` succeeded, no container ran out of memory and the
target's Synapse stayed under ``--max-share`` (75 %) of its memory.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
import threading
import time
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[3]
COMPOSE = ROOT / "server/deploy/dev/compose.yaml"
SCALE = ROOT / "tests/e2e/wp2/scale.py"
#: compose service of each server's Synapse and of its PostgreSQL
SERVICES = {"hs1": ("hs1", "hs1-db"), "hs2": ("hs2", "hs2-db")}
UNITS = {"B": 1, "kB": 1e3, "KiB": 1024, "MB": 1e6, "MiB": 1024**2, "GB": 1e9, "GiB": 1024**3}
MIB = 1024 * 1024
#: Synapse's user directory; the baseline stops the background updates that fill them
DIRECTORY_TABLES = (
    "user_directory",
    "user_directory_search",
    "users_in_public_rooms",
    "users_who_share_private_rooms",
)


class Recorder:
    def __init__(self, out: Path | None) -> None:
        self._out = out
        self._lock = threading.Lock()
        self.started = time.monotonic()
        self.records: list[dict[str, Any]] = []

    def __call__(self, name: str, **values: Any) -> dict[str, Any]:
        entry = {"name": name, "t": round(time.monotonic() - self.started, 1), **values}
        line = json.dumps(entry, ensure_ascii=False)
        with self._lock:
            self.records.append(entry)
            if self._out is not None:
                with self._out.open("a", encoding="utf-8") as fh:
                    fh.write(line + "\n")
        if not name.startswith("sample"):
            print(line, flush=True)
        return entry


def run(*args: str, check: bool = True) -> str:
    done = subprocess.run(args, capture_output=True, text=True, check=False)  # noqa: S603
    if check and done.returncode != 0:
        raise RuntimeError(f"{' '.join(args)}: {done.stderr.strip()[-500:]}")
    return done.stdout


def compose(*args: str) -> str:
    return run("docker", "compose", "-f", str(COMPOSE), *args)


def container(service: str) -> str:
    found = compose("ps", "-q", service).strip()
    if not found:
        raise RuntimeError(f"{service} is not running: tools/dev/env.sh up first")
    return found


def running_containers() -> list[str]:
    return [line for line in compose("ps", "-q").split() if line]


def docker_size(text: str) -> int:
    """A size as ``docker update --memory`` takes it: 2g, 1536m."""
    match = re.fullmatch(r"([0-9.]+)([kmg]?)b?", text.strip().lower())
    if not match:
        raise ValueError(f"not a memory size: {text}")
    return int(float(match.group(1)) * 1024 ** "_kmg".index(match.group(2) or "_"))


def size_of(text: str) -> int:
    match = re.fullmatch(r"([0-9.]+)\s*([A-Za-z]+)", text.strip())
    if not match:
        return 0
    return int(float(match.group(1)) * UNITS.get(match.group(2), 1))


def pin(target: str, memory: str) -> dict[str, Any]:
    """Core 0 for the target's Synapse and database, the other cores for the rest."""
    cores = os.cpu_count() or 1
    if cores < 2:
        raise RuntimeError("needs at least two cores: one for the server under test")
    rest = f"1-{cores - 1}"
    synapse, db = (container(s) for s in SERVICES[target])
    for cid in running_containers():
        if cid not in (synapse, db):
            run("docker", "update", "--cpuset-cpus", rest, cid)
    run("docker", "update", "--cpuset-cpus", "0", db)
    run(
        "docker",
        "update",
        "--cpuset-cpus",
        "0",
        "--memory",
        memory,
        "--memory-swap",
        memory,
        synapse,
    )
    return {
        "target": target,
        "cores": cores,
        "target_cpuset": "0",
        "others_cpuset": rest,
        "synapse_memory": memory,
    }


def unpin() -> None:
    cores = os.cpu_count() or 1
    total = os.sysconf("SC_PAGE_SIZE") * os.sysconf("SC_PHYS_PAGES")
    for cid in running_containers():
        run("docker", "update", "--cpuset-cpus", f"0-{cores - 1}", cid, check=False)
        # The memory limit cannot be removed, only raised to the whole machine.
        run("docker", "update", "--memory", str(total), "--memory-swap", "-1", cid, check=False)


def synapse_rss(cid: str) -> int:
    """Resident memory of the Synapse process (PID 1 in the dev containers)."""
    status = run("docker", "exec", cid, "cat", "/proc/1/status", check=False)
    match = re.search(r"^VmRSS:\s+(\d+) kB", status, re.MULTILINE)
    return int(match.group(1)) * 1024 if match else 0


def psql(db: str, query: str) -> str:
    command = ("docker", "exec", db, "psql", "-U", "synapse", "-d", "synapse", "-Atc", query)
    return run(*command).strip()


def storage(server: str) -> dict[str, Any]:
    db = container(SERVICES[server][1])
    synapse = container(SERVICES[server][0])
    counts = psql(
        db,
        "SELECT (SELECT count(*) FROM events), (SELECT count(*) FROM current_state_events),"
        " (SELECT count(*) FROM state_groups_state), (SELECT count(*) FROM rooms),"
        " (SELECT count(*) FROM users), (SELECT count(*) FROM devices)",
    ).split("|")
    data_dir = run("docker", "exec", db, "du", "-sb", "/var/lib/postgresql", check=False).split()
    media = run("docker", "exec", synapse, "du", "-sb", "/data", check=False).split()
    return {
        "server": server,
        "database_bytes": int(psql(db, "SELECT pg_database_size('synapse')")),
        "data_dir_bytes": int(data_dir[0]) if data_dir else None,
        "synapse_data_bytes": int(media[0]) if media else None,
        "events": int(counts[0]),
        "current_state_events": int(counts[1]),
        "state_groups_state": int(counts[2]),
        "rooms": int(counts[3]),
        "users": int(counts[4]),
        "devices": int(counts[5]),
    }


def user_directory_bytes(server: str) -> int:
    """The tables of Synapse's user directory. With the baseline only the profile of each
    local account is in them (some hundred bytes each), never the pairs of members."""
    total = " + ".join(f"pg_total_relation_size('{t}')" for t in DIRECTORY_TABLES)
    return int(psql(container(SERVICES[server][1]), f"SELECT {total}"))


def largest_tables(server: str) -> list[tuple[str, int]]:
    rows = psql(
        container(SERVICES[server][1]),
        "SELECT c.relname, pg_total_relation_size(c.oid) FROM pg_class c"
        " JOIN pg_namespace n ON n.oid = c.relnamespace"
        " WHERE n.nspname = 'public' AND c.relkind = 'r' ORDER BY 2 DESC LIMIT 12",
    )
    return [(name, int(size)) for name, size in (row.split("|") for row in rows.splitlines())]


def sample(record: Recorder, label: str) -> dict[str, Any]:
    ids = {
        f"{server}.{part}": container(service)
        for server, services in SERVICES.items()
        for part, service in zip(("synapse", "db"), services, strict=True)
    }
    stats = run("docker", "stats", "--no-stream", "--format", "{{json .}}", *ids.values())
    by_id: dict[str, dict[str, Any]] = {}
    for line in stats.splitlines():
        entry = json.loads(line)
        by_id[entry["ID"]] = entry
    values: dict[str, Any] = {}
    for key, cid in ids.items():
        entry = next((v for k, v in by_id.items() if cid.startswith(k) or k.startswith(cid)), None)
        if entry is None:
            continue
        values[f"{key}_mib"] = round(size_of(entry["MemUsage"].split("/")[0]) / MIB, 1)
        values[f"{key}_cpu"] = float(entry["CPUPerc"].rstrip("%") or 0)
        if key.endswith("synapse"):
            values[f"{key}_rss_mib"] = round(synapse_rss(cid) / MIB, 1)
    return record("sample" + label, **values)


def oom_killed() -> dict[str, bool]:
    found = {}
    for services in SERVICES.values():
        for service in services:
            state = run("docker", "inspect", "-f", "{{.State.OOMKilled}}", container(service))
            found[service] = state.strip() == "true"
    return found


def wait_healthy(service: str, timeout_s: float = 180) -> None:
    deadline = time.monotonic() + timeout_s
    while time.monotonic() < deadline:
        status = run(
            "docker", "inspect", "-f", "{{.State.Health.Status}}", container(service), check=False
        ).strip()
        if status == "healthy":
            return
        time.sleep(2)
    raise RuntimeError(f"{service} did not become healthy")


def sampler(record: Recorder, every: float, stop: threading.Event) -> None:
    n = 0
    while not stop.wait(every if n else 0):
        try:
            sample(record, "")
            if n % 10 == 0:
                for server in SERVICES:
                    record("storage", **storage(server))
        except (RuntimeError, ValueError) as e:
            record("sample_error", error=str(e)[:300])
        n += 1


def run_scale(record: Recorder, args: argparse.Namespace, stamp: str) -> int:
    command = [
        sys.executable,
        str(SCALE),
        "newchannel",
        "--members",
        str(args.members),
        "--remote",
        str(args.remote),
        "--stamp",
        stamp,
        "--key",
        args.key,
    ]
    if args.space:
        command += ["--space", args.space]
    record("scale.command", argv=command[1:])
    with subprocess.Popen(  # noqa: S603
        command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, cwd=SCALE.parent
    ) as process:
        assert process.stdout is not None
        for line in process.stdout:
            line = line.strip()
            try:
                entry = json.loads(line)
            except ValueError:
                if line:
                    record("scale.output", line=line[:500])
                continue
            name = entry.pop("name", "record")
            record(f"scale.{name}", **entry)
    return process.returncode


def summary(record: Recorder, target: str) -> dict[str, Any]:
    samples = [r for r in record.records if r["name"] == "sample"]
    after = [r for r in record.records if r["name"] == "sample.after_restart"]
    result: dict[str, Any] = {"target": target, "samples": len(samples)}
    for key in sorted({k for r in samples for k in r if k.endswith("_mib")}):
        values = [r[key] for r in samples if key in r]
        result[f"{key}_peak"] = max(values, default=None)
        result[f"{key}_last"] = values[-1] if values else None
        if after:
            result[f"{key}_after_restart"] = after[-1].get(key)
    stores = [r for r in record.records if r["name"] == "storage"]
    for server in SERVICES:
        mine = [r for r in stores if r["server"] == server]
        if mine:
            result[f"{server}.database_mib_first"] = round(mine[0]["database_bytes"] / MIB, 1)
            result[f"{server}.database_mib_last"] = round(mine[-1]["database_bytes"] / MIB, 1)
    for r in record.records:
        if r["name"] == "scale.newchannel.space_joins":
            result["space_joins_s"] = r.get("seconds")
        elif r["name"] == "scale.newchannel.reconciler_caught_up_with_the_joins":
            result["reconciler_caught_up_s"] = r.get("seconds")
        elif r["name"] == "scale.newchannel.everyone_in_the_new_channel":
            result["new_channel_local_joined_s"] = r.get("local_joined_s")
            result["new_channel_remote_invited_after_s"] = r.get("remote_invited_after_s")
        elif r["name"] == "scale.newchannel.rooms":
            result["general"] = r.get("general")
            result["new_channel"] = r.get("big")
    return result


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--target", choices=sorted(SERVICES), default="hs2")
    parser.add_argument("--members", type=int, default=5000)
    parser.add_argument("--remote", type=int, default=50, help="members on hs2")
    parser.add_argument("--space", help="carry on with this community of an earlier run")
    parser.add_argument("--stamp", help="the stamp of that run (default: a new one)")
    parser.add_argument("--key", default="new", help="key of the channel to add")
    parser.add_argument("--memory", default="2g", help="memory of the target's Synapse")
    parser.add_argument(
        "--max-share",
        type=float,
        default=0.75,
        help="exit 1 when the target's Synapse used more than this share of --memory",
    )
    parser.add_argument("--every", type=float, default=15.0, help="seconds between samples")
    parser.add_argument("--settle", type=float, default=120.0, help="seconds after the restart")
    parser.add_argument("--label", default="", help="free text for the environment record")
    parser.add_argument("--keep-limits", action="store_true")
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    if args.space and not args.stamp:
        parser.error("--space needs the --stamp of the run that made the community")
    record = Recorder(args.out)
    stamp = args.stamp or f"{time.time_ns() // 1_000_000 % 10**10}"
    revision = run("git", "-C", str(ROOT), "rev-parse", "--short", "HEAD", check=False).strip()
    record(
        "environment",
        revision=revision,
        stamp=stamp,
        label=args.label,
        members=args.members,
        remote=args.remote,
        space=args.space,
        key=args.key,
        **pin(args.target, args.memory),
    )
    stop = threading.Event()
    thread = threading.Thread(target=sampler, args=(record, args.every, stop), daemon=True)
    try:
        thread.start()
        status = run_scale(record, args, stamp)
        stop.set()
        thread.join()
        for server in SERVICES:
            record("storage", **storage(server))
            record("largest_tables", server=server, tables=largest_tables(server))
            record("user_directory", server=server, bytes=user_directory_bytes(server))
        record("oom_killed", **oom_killed())
        service = SERVICES[args.target][0]
        compose("restart", service)
        wait_healthy(service)
        time.sleep(args.settle)
        for _ in range(3):
            sample(record, ".after_restart")
            time.sleep(args.every)
        killed = oom_killed()
        record("oom_killed", **killed)
    finally:
        stop.set()
        if not args.keep_limits:
            unpin()
    result = record("summary", scale_exit=status, space_stamp=stamp, **summary(record, args.target))
    print(json.dumps(result, ensure_ascii=False, indent=2))
    limit_mib = docker_size(args.memory) / MIB
    peak = result.get(f"{args.target}.synapse_mib_peak") or 0
    too_much = peak > args.max_share * limit_mib
    if too_much:
        print(
            f"{args.target}'s Synapse used {peak:.0f} MiB, more than {args.max_share:.0%}"
            f" of {limit_mib:.0f} MiB"
        )
    return 0 if status == 0 and not any(killed.values()) and not too_much else 1


if __name__ == "__main__":
    sys.exit(main())
