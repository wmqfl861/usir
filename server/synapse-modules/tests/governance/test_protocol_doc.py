# SPDX-License-Identifier: AGPL-3.0-only
"""docs/protocol/wp10-servers.md against the contracts and the code.

Others build their servers and directories from that document, without our code. So its
examples are requests and answers that the contracts allow and this server reads, the
words it lists are all there are, and its numbers are those of the code.
"""

from __future__ import annotations

import base64
import hashlib
import json
import re
import tomllib
from collections.abc import Iterator
from pathlib import Path
from typing import Any
from urllib.parse import quote

import pytest
import yaml
from jsonschema import Draft202012Validator
from referencing import Registry, Resource
from referencing.jsonschema import DRAFT202012

from usir_synapse.common import constants
from usir_synapse.common.ratelimit import Limit
from usir_synapse.directory import SUBMIT_TIMEOUT_MS, asks, removal, submitter
from usir_synapse.directory.listing import LISTING_LIMIT
from usir_synapse.governance import PROBE_TIMEOUT_MS, evidence, handover, servers
from usir_synapse.governance.megolm import check_event
from usir_synapse.governance.reports import COMMENT_MAX
from usir_synapse.governance.version import VERSION_LIMIT

ROOT = Path(__file__).resolve().parents[4]
CONTRACTS = ROOT / "contracts"
DOCUMENT = (ROOT / "docs/protocol/wp10-servers.md").read_text(encoding="utf-8")
#: The directory's defaults, all of them.
DIRECTORY = tomllib.loads(
    (ROOT / "server/directory/config/example.toml").read_text(encoding="utf-8")
)
SAMPLES = json.loads(
    (CONTRACTS / "testvectors/report/megolm-evidence.json").read_text(encoding="utf-8")
)["checks"]

BASE = "https://contracts.invalid/"
PUBLIC, OF_DIRECTORY = "public-governance.yaml", "directory.yaml"
HTTP: dict[str, dict[str, Any]] = {
    path.name: yaml.safe_load(path.read_text(encoding="utf-8"))
    for path in (CONTRACTS / "http").glob("*.yaml")
}
REGISTRY: Registry = Registry().with_resources(
    (BASE + name, Resource.from_contents(contents, default_specification=DRAFT202012))
    for name, contents in {
        **{f"http/{name}": contents for name, contents in HTTP.items()},
        "events/defs.schema.json": json.loads(
            (CONTRACTS / "events/defs.schema.json").read_text(encoding="utf-8")
        ),
    }.items()
)

SECOND, MINUTE, HOUR, DAY = 1000, 60_000, 3_600_000, 86_400_000
KIB, MIB = 1024, 1024 * 1024


def operations() -> dict[tuple[str, str], tuple[str, dict[str, Any]]]:
    """What servers ask of each other and of the directory: where it stands, and it."""
    return {
        (file, item[method]["operationId"]): (
            f"{file}#/paths/{quote(path.replace('/', '~1'), safe='~')}/{method}",
            item[method],
        )
        for file, begins in ((PUBLIC, constants.HTTP_PUBLIC_V1 + "/"), (OF_DIRECTORY, "/v1/"))
        for path, item in HTTP[file]["paths"].items()
        if path.startswith(begins)
        for method in ("get", "post")
        if method in item
    }


def examples() -> Iterator[tuple[tuple[str, str, str], Any]]:
    """The JSON blocks. A comment above each says what it is: the contract, the operation,
    and the request or the status of the answer."""
    comment = r"<!-- example: (\S+) (\S+) (\S+) -->\n"
    for said, block in re.findall(
        rf"((?:{comment.replace('(', '(?:')})+)```json\n(.+?)```", DOCUMENT, re.DOTALL
    ):
        for what in re.findall(comment, said):
            yield what, json.loads(block)


EXAMPLES: dict[tuple[str, str, str], list[Any]] = {}
for _what, _example in examples():
    EXAMPLES.setdefault(_what, []).append(_example)
(LISTING,) = EXAMPLES[PUBLIC, "getListing", "200"]
(ANNOUNCED,) = EXAMPLES[PUBLIC, "receiveReport", "request"]
(REPORT,) = EXAMPLES[PUBLIC, "fetchReport", "200"]


def test_there_is_an_example_of_every_operation() -> None:
    assert {(file, operation) for file, operation, _ in EXAMPLES} == set(operations())
    above = re.findall(r"^(.*)\n```json$", DOCUMENT, re.MULTILINE)
    assert all(line.startswith("<!-- example: ") for line in above)


@pytest.mark.parametrize("what", EXAMPLES, ids=" ".join)
def test_the_contract_allows_the_examples(what: tuple[str, str, str]) -> None:
    file, operation, which = what
    here, op = operations()[file, operation]
    part = "requestBody" if which == "request" else f"responses/{which}"
    given = op["requestBody"] if which == "request" else op["responses"][which]
    body = given.get("$ref", f"{here}/{part}") + "/content/application~1json/schema"
    schema = Draft202012Validator({"$ref": f"{BASE}http/{body}"}, registry=REGISTRY)
    for example in EXAMPLES[what]:
        assert not [e.message for e in schema.iter_errors(example)]
    assert not schema.is_valid({})


def test_the_space_id_comes_out_as_the_document_says() -> None:
    """The fixture has it from Synapse, and is what the directory is tested with."""
    fixtures = json.loads(
        (ROOT / "server/directory/tests/fixtures/create_events.json").read_text(encoding="utf-8")
    )
    space_id = LISTING["card"]["space_id"]
    assert space_id in [
        case["room_id"] for case in fixtures["cases"] if case["event"] == LISTING["create_event"]
    ]
    (canonical,) = re.findall(r"^\{.+\}$", DOCUMENT, re.MULTILINE)
    digest = base64.urlsafe_b64encode(hashlib.sha256(canonical.encode()).digest())
    assert space_id == "!" + digest.decode().rstrip("=")


def test_the_secret_of_a_submission_is_made_and_known_as_the_document_says() -> None:
    (submission,) = EXAMPLES[OF_DIRECTORY, "submit", "request"]
    digest = base64.urlsafe_b64encode(hashlib.sha256(submission["ask"].encode()).digest())
    assert LISTING["ask_sha256"] == digest.decode().rstrip("=")
    said = "‖ 换行 ‖".join([f'"{asks.CONTEXT.decode()}" ', " 目录的地址 ", " 空间 ID)"])
    assert said in DOCUMENT


def test_this_server_reads_the_examples() -> None:
    (version,) = EXAMPLES[PUBLIC, "getVersion", "200"]
    assert servers.shows_module(version)
    (pickup,) = EXAMPLES[PUBLIC, "fetchReport", "request"]
    assert pickup["pickup_token"] == ANNOUNCED["pickup_token"]
    *_, refusal = EXAMPLES[OF_DIRECTORY, "submit", "403"]
    assert removal.removal_in(refusal) == refusal["removal"]
    report = handover.parse_copy(
        REPORT, report_id=ANNOUNCED["report_id"], from_server=ANNOUNCED["from_server"]
    )
    (cited,), (key,) = REPORT["report"]["evidence"], report.keys
    (event,) = (c["event"] for c in SAMPLES if c["event"]["event_id"] == cited["event_id"])
    assert key is not None
    checked = check_event(key, event, room_id=cited["room_id"], reporter="@bo:hs2.usir.test")
    assert checked.event == {"type": cited["event_type"], "content": cited["content"]}
    assert (cited["sender"], cited["origin_server_ts"]) == (
        event["sender"],
        event["origin_server_ts"],
    )


def rows(header: str) -> list[list[str]]:
    """The cells of the table with that header."""
    table = DOCUMENT.split(f"\n{header}\n", 1)[1].split("\n\n", 1)[0]
    return [line.strip("| ").split(" | ") for line in table.splitlines()[1:]]


def quoted(text: str) -> list[str]:
    return re.findall(r"`([^`]+)`", text)


def test_the_words_are_all_there_are() -> None:
    # A feature is what the paths of a public API begin with.
    features = {word for first, *_ in rows("| 功能 | 意思 |") for word in quoted(first)}
    assert features == set(EXAMPLES[PUBLIC, "getVersion", "200"][0]["features"])
    paths = [path for contract in HTTP.values() for path in contract.get("paths", ())]
    begins = {path.split("/")[4] for path in paths if path.startswith(constants.HTTP_PUBLIC_V1)}
    assert features == begins - {"version"}

    answers = [first for first, *_ in rows("| 回答 | 意思 | 提交的一方接着怎么做 |")]
    results = {quoted(first)[0] for first in answers if first.startswith("202，`")}
    said = HTTP[OF_DIRECTORY]["components"]["schemas"]["Submitted"]["properties"]["result"]
    assert results == set(re.findall(r"\b([a-z_]+): ", said["description"]))

    reasons = {word for first, *_ in rows("| `reason` | 意思 |") for word in quoted(first)}
    said = HTTP[OF_DIRECTORY]["components"]["schemas"]["Rejected"]["allOf"][1]
    several = re.findall(r"\b[a-z]+(?:_[a-z]+)+\b", said["properties"]["reason"]["description"])
    assert reasons == {"removed", *several}

    failures = {word for _, last in rows("| 检查 | `failure` |") for word in quoted(last)}
    sampled = {c["result"]["failure"] for c in SAMPLES if "failure" in c["result"]}
    assert failures == {"redacted", "not_encrypted"} | {
        "message_" if word.startswith("message_") else word for word in sampled
    }


def often(limit: Limit) -> str:
    return f"每秒 {limit.per_second:g} 次，最多攒 {limit.burst} 次"


def hourly(limit: Limit) -> str:
    assert limit.per_second * 3600 == pytest.approx(limit.burst)
    return f"每小时一共 {limit.burst} 份"


FETCH, RECHECK, LIMITS, REPORTS = (
    DIRECTORY[part] for part in ("fetch", "recheck", "limits", "reports")
)


@pytest.mark.parametrize(
    "said",
    [
        # Section 2: the directory's fetches.
        f"连接最多等 {FETCH['connect_timeout_ms'] // SECOND} 秒，"
        f"一次请求最多 {FETCH['timeout_ms'] // SECOND} 秒，"
        f"应答最多读 {FETCH['max_response_bytes'] // KIB} KiB",
        # Section 3: how long an answer counts, and how long somebody waits for it.
        f"| 是 U社 的服务器 | {servers.PROBE_OK_TTL_MS // HOUR} 小时 |",
        f"| 不是 | {servers.PROBE_OTHER_TTL_MS // HOUR} 小时 |",
        f"先问再放行，最多等 {PROBE_TIMEOUT_MS // SECOND} 秒",
        # Section 4: submitting, and pulling again.
        f"U社 的服务器等 {submitter.DEBOUNCE_MS // SECOND} 秒，连着改几次只提交一次",
        f"最多等 {DIRECTORY['server']['submit_wait_ms'] // SECOND} 秒就回答",
        f"U社 的服务器等 {SUBMIT_TIMEOUT_MS // SECOND} 秒。",
        f"连着 {submitter.GIVE_UP_MS // DAY} 天目录都没有取到，就不用再提交了",
        f"{submitter.BACKOFF_MIN_MS // MINUTE} 分钟以后再提交。一直是这样，"
        f"就每次隔得和它已经持续的时间一样长，最长 {submitter.UNREACHABLE_MAX_MS // HOUR} 小时",
        f"{submitter.BACKOFF_MIN_MS // MINUTE} 分钟以后再提交，每次加倍，"
        f"最长隔 {submitter.BACKOFF_MAX_MS // HOUR} 小时",
        f"满 {RECHECK['unreachable_delist_after_ms'] // DAY} 天就下架，然后每天取一次；"
        f"满 {RECHECK['unreachable_retry_for_ms'] // DAY} 天还取不到就不再取",
        f"取不到时隔 {RECHECK['pending_retry_ms'] // MINUTE} 分钟再取，"
        f"{RECHECK['pending_attempts']} 次都取不到就忘掉",
        f"运营者写的话，最多 {removal.MESSAGE_MAX} 个字符",
        f"距离上一次不到 {submitter.FRESH_MS // MINUTE} 分钟的除外",
        # Section 5: a page of results.
        f"一页有 {LIMITS['page_size']} 个",
        f"最多翻到第 {LIMITS['max_offset']} 个左右",
        # Section 6: announcing a report, picking it up, and what it holds.
        f"发的一方等 {handover.ANNOUNCE_TIMEOUT_MS // SECOND} 秒",
        f"过一会儿再通知，从举报的时候算起最多 {handover.HAND_OVER_MS // DAY} 天",
        f"| 没有得到 200 或 202 | {handover.FIRST_RETRY_MS // SECOND} 秒，以后每次加倍，"
        f"最长 {handover.MAX_RETRY_MS // MINUTE} 分钟。"
        f"举报过了 {handover.EAGER_MS // HOUR} 小时以后，每小时一次 |",
        f"| 对方收下了，没有来取 | {handover.PICKUP_WAIT_MS // MINUTE} 分钟。"
        f"举报过了 {handover.EAGER_MS // HOUR} 小时以后，{handover.SLOW_MS // HOUR} 小时 |",
        f"| 对方来取了 | {handover.CHECKS_MS[0] // MINUTE} 分钟。",
        f"分别是 {handover.CHECKS_MS[1] // HOUR} 小时、{handover.CHECKS_MS[2] // HOUR} 小时"
        f"和 {handover.CHECKS_MS[3] // HOUR} 小时；"
        f"取了 {len(handover.CHECKS_MS) + 1} 次的不再通知",
        f"口令从第一次写在通知里的时候起 {handover.TTL_MS // HOUR} 小时有效",
        f"收的一方最多等 {handover.FETCH_TIMEOUT_MS // SECOND} 秒，"
        f"目录连同找服务器一共最多等 {REPORTS['pickup_timeout_ms'] // SECOND} 秒，"
        f"应答都最多读 {handover.FETCH_MAX_BYTES // MIB} MiB",
        f"举报人写的话，最多 {COMMENT_MAX} 个字符",
        f"| `evidence` | 最多 {handover.MAX_RESULTS} 条",
        f"里面只有 `body`，最多 {evidence.MAX_BODY} 个字符",
        f"最多 {evidence.CONTENT_MAX} 字节，最多 {evidence.CONTENT_LEVELS} 层",
        # Section 7: the limits.
        f"`GET /_usir/public/v1/version` | {often(VERSION_LIMIT)} |",
        f"`GET /_usir/public/v1/listing/{{space_id}}` | {often(LISTING_LIMIT)} |",
        f"`POST /_usir/public/v1/reports/inbound` | {often(handover.INBOUND_LIMIT)}；"
        f"新的举报{hourly(handover.INBOUND_CALLER_LIMIT)}，"
        f"留下的每天一共 {handover.INBOUND_BYTES.amount // MIB} MiB；"
        f"同时等着取的 {handover.INBOUND_WAITING_PER_CALLER} 份 |",
        f"`POST /_usir/public/v1/reports/{{report_id}}/pickup` | {often(handover.PICKUP_LIMIT)} |",
        f"不管是谁发的，{hourly(handover.INBOUND_SERVER_LIMIT)}；"
        f"同时等着取的一共 {handover.INBOUND_WAITING_MAX} 份。"
        f"通知和取件的正文最多 {handover.REQUEST_MAX // KIB} KiB",
        f"每个来源地址每分钟 {LIMITS['requests_per_caller_per_minute']} 次",
        f"要在 {DIRECTORY['server']['body_timeout_ms'] // SECOND} 秒之内到齐",
        f"每个来源地址每小时 {LIMITS['submit_per_caller_per_hour']} 次，"
        f"每台服务器每小时 {LIMITS['submit_per_server_per_hour']} 次；"
        f"一台服务器最多有 {LIMITS['pending_per_server']} 个社群在等第一次取",
        f"每个来源地址每天 {REPORTS['per_caller_per_day']} 份，"
        f"留下的每天一共 {REPORTS['bytes_per_caller_per_day'] // MIB} MiB，"
        f"同时等着取的 {REPORTS['waiting_per_caller']} 份；"
        f"每台服务器每小时 {REPORTS['per_server_per_hour']} 份；"
        f"同时等着取的一共 {REPORTS['waiting_max']} 份",
    ],
)
def test_the_document_has_the_numbers_of_the_code(said: str) -> None:
    assert said in DOCUMENT


def test_what_the_document_says_of_both_is_so_for_both() -> None:
    """ "每天", "一天" and "每小时" of section 4, and the size of a report of section 6."""
    assert (RECHECK["interval_ms"], RECHECK["outage_retry_ms"]) == (DAY, HOUR)
    assert submitter.RESUBMIT_MS == handover.INBOUND_BYTES.window_ms == DAY
    # A directory that is not told any more has delisted the community by itself.
    assert RECHECK["unreachable_delist_after_ms"] < submitter.GIVE_UP_MS
    assert REPORTS["max_copy_bytes"] == handover.FETCH_MAX_BYTES
