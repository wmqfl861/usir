# SPDX-License-Identifier: AGPL-3.0-only
"""docs/protocol/wp2-communities.md against the contracts and the code.

Others build their apps and servers from that document, without our code. So its examples
are what the contracts allow and this server writes, the words it lists are all there are,
and its numbers are those of the code.
"""

from __future__ import annotations

import base64
import hashlib
import json
import re
from pathlib import Path
from typing import Any
from urllib.parse import quote

import pytest
import yaml
from canonicaljson import encode_canonical_json
from jsonschema import Draft202012Validator
from referencing import Registry, Resource
from referencing.jsonschema import DRAFT202012
from synapse.api.room_versions import RoomVersions
from synapse.events import make_event_from_dict
from test_events import PARSED, validator
from wp2_fakes import MEMBER, start_server

from usir_synapse.common import error_codes, service, withdrawals
from usir_synapse.common.ratelimit import Limit
from usir_synapse.community import (
    ENDED_CHANNEL_MS,
    answers,
    departures,
    http,
    plan,
    preview,
    reconciler,
    store,
)
from usir_synapse.community import events as ev
from usir_synapse.community.rules import (
    LEVELS_BYTES,
    Desired,
    Reason,
    Rejection,
    _listed_bytes,
)
from usir_synapse.media import GB, MB
from usir_synapse.retention import DISSOLVED_CHANNELS_MS, existence

ROOT = Path(__file__).resolve().parents[4]
CONTRACTS = ROOT / "contracts"
DOCUMENT = (ROOT / "docs/protocol/wp2-communities.md").read_text(encoding="utf-8")

BASE = "https://contracts.invalid/"
CLIENT, PUBLIC = "client-community.yaml", "public-community.yaml"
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

#: The JSON blocks, by what the comment above each says that it is.
BLOCKS = re.findall(r"^<!-- example: (.+) -->\n```json\n((?:.+\n)+)```$", DOCUMENT, re.MULTILINE)
EXAMPLES: dict[str, Any] = {what: json.loads(block) for what, block in BLOCKS}
#: What the module writes into the rooms and what an applicant sends, without a contract.
OF_MATRIX = {
    "create space",
    "create channel",
    "knock",
    "m.room.join_rules",
    "m.room.member with org.usir.cause",
    "m.space.child",
    "power levels chat",
    "power levels space",
}
OF_EVENTS = sorted(what for what in EXAMPLES if what.startswith("org.usir."))
OF_HTTP = sorted(what for what in EXAMPLES if ".yaml " in what)

SERVER = "hs1.usir.test"
SETTINGS = ev.parse_settings(EXAMPLES["org.usir.community"])
STATUS = ev.parse_status(EXAMPLES["org.usir.community.status"])
SPACE, CHANNEL = EXAMPLES["create space"], EXAMPLES["create channel"]
SPACE_ID = CHANNEL["content"]["org.usir.origin"]["space_id"]
#: Every setting an operator can change, by its key.
TUNABLES = {
    tunable.key: tunable
    for tunable in start_server(
        subpackages=("community", "retention", "media", "governance")
    ).module.ctx.tunables.definitions()
}


def section(title: str) -> str:
    """What stands under that heading, down to the next one."""
    return re.split(r"^#{2,3} ", DOCUMENT.split(f"# {title}\n", 1)[1], maxsplit=1, flags=re.M)[0]


def rows(title: str, header: str) -> list[list[str]]:
    """The cells of the table with that header, under that heading."""
    table = section(title).split(f"\n{header}\n", 1)[1].split("\n\n", 1)[0]
    return [line.strip("| ").split(" | ") for line in table.splitlines()[1:]]


def quoted(text: str) -> list[str]:
    return re.findall(r"`([^`]+)`", text)


# ---------------------------------------------------------------------------
# The examples


def test_every_example_says_what_it_is() -> None:
    above = re.findall(r"^(.*)\n```json$", DOCUMENT, re.MULTILINE)
    assert len(above) == len(BLOCKS) == len(EXAMPLES)
    assert set(EXAMPLES) == OF_MATRIX | {*OF_EVENTS} | {*OF_HTTP}


@pytest.mark.parametrize("what", OF_EVENTS)
def test_the_contract_allows_the_event(what: str) -> None:
    content = EXAMPLES[what]
    schema = validator(f"field.{what}" if what == ev.CAUSE_FIELD else what)
    assert not [e.message for e in schema.iter_errors(content)]
    assert not schema.is_valid({"v": 1})
    if what in PARSED:
        assert PARSED[what](content).content() == content


@pytest.mark.parametrize("what", OF_HTTP)
def test_the_contract_allows_the_request_or_answer(what: str) -> None:
    file, name, which = what.split()
    [(path, method, operation)] = [
        (path, method, operation)
        for path, item in HTTP[file]["paths"].items()
        for method, operation in item.items()
        if operation["operationId"] == name
    ]
    given = operation["requestBody"] if which == "request" else operation["responses"][which]
    part = "requestBody" if which == "request" else f"responses/{which}"
    here = f"{file}#/paths/{quote(path.replace('/', '~1'), safe='~')}/{method}/{part}"
    where = f"{BASE}http/{given.get('$ref', here)}/content/application~1json/schema"
    schema = Draft202012Validator({"$ref": where}, registry=REGISTRY)
    assert not [e.message for e in schema.iter_errors(EXAMPLES[what])]
    assert not schema.is_valid({})


def test_the_room_ids_come_out_as_the_document_says() -> None:
    def made(event: dict[str, Any]) -> tuple[str, str, str]:
        """The canonical JSON, its hash and the ID of the room, as the document says it."""
        same = {"type": "m.room.create", "state_key": "", "depth": 1}
        same |= {"auth_events": [], "prev_events": []}
        seen = {key: event[key] for key in ("content", "sender", "origin_server_ts")}
        canonical = encode_canonical_json(seen | same)
        digest = base64.b64encode(hashlib.sha256(canonical).digest()).decode().rstrip("=")
        whole = seen | same | {"hashes": {"sha256": digest}}
        of_whole = hashlib.sha256(encode_canonical_json(whole)).digest()
        room_id = "!" + base64.urlsafe_b64encode(of_whole).decode().rstrip("=")
        # Synapse says the same.
        assert make_event_from_dict(whole, RoomVersions.V12).room_id == room_id
        return canonical.decode(), digest, room_id

    canonical, digest, space_id = made(SPACE)
    assert canonical in DOCUMENT.splitlines()
    assert f"它的哈希是 `{digest}`。第 4 步得到 `{space_id}`。" in DOCUMENT
    assert space_id == SPACE_ID
    marker = CHANNEL["content"]["org.usir.origin"]
    _, _, room_id = made(CHANNEL)
    assert f"算出来是 `{room_id}`。" in DOCUMENT
    assert STATUS.channels[marker["key"]] == room_id
    assert {**SPACE, "origin_server_ts": 0, "content": {}} == {
        **CHANNEL,
        "origin_server_ts": 0,
        "content": {},
    }


def test_the_creation_events_say_what_this_server_writes() -> None:
    assert SPACE["sender"] == f"@{service.DEFAULT_LOCALPART}:{SERVER}"
    assert SPACE["content"]["org.usir.origin"] == ev.origin(encrypted=True)
    marker = CHANNEL["content"]["org.usir.origin"]
    channel = ev.ChannelMarker(SPACE_ID, marker["key"], marker["kind"])
    assert marker == ev.origin(encrypted=True, channel=channel)
    assert SPACE["content"] == {
        "room_version": "12",
        "type": "m.space",
        "org.usir.origin": SPACE["content"]["org.usir.origin"],
    }
    assert CHANNEL["content"] == {"room_version": "12", "org.usir.origin": marker}


def example_community(**changes: Any) -> Desired:
    """The community of the examples, with one admin and somebody who is muted."""
    [admin] = set(EXAMPLES["power levels space"]["users"]) - {SETTINGS.owner}
    [muted] = (user for user, at in EXAMPLES["power levels chat"]["users"].items() if at < 0)
    values = {
        "settings": SETTINGS,
        "roles": ev.Roles((admin,)),
        "channels": ev.parse_channels(EXAMPLES["org.usir.community.channels"]),
        "mutes": {muted: ev.Mute(2)},
        "encrypted": True,
    }
    return Desired(**(values | changes))


def written(community: Desired) -> tuple[dict[Any, Any], dict[str, dict[Any, Any]]]:
    """The state of the space and of each channel, as the reconciler brings it about."""
    space = plan.space_target(community, STATUS.channels, [], SERVER)
    return space, {
        spec.kind: plan.channel_target(community, SPACE_ID, spec, SERVER, 1)
        for spec in community.channels.channels
    }


def test_the_reconciler_writes_the_examples() -> None:
    space, channels = written(example_community())
    chat = channels["chat"]
    assert space[(plan.PL, "")] == EXAMPLES["power levels space"]
    assert space[(plan.SPACE_CHILD, STATUS.channels["general"])] == EXAMPLES["m.space.child"]
    assert chat[(plan.PL, "")] == EXAMPLES["power levels chat"]
    assert chat[(plan.JOIN_RULES, "")] == EXAMPLES["m.room.join_rules"]
    assert example_community().channels.channels == http.DEFAULT_CHANNELS

    undone = EXAMPLES["m.room.member with org.usir.cause"]
    assert undone["membership"] == "leave"
    assert not [*validator(f"field.{ev.CAUSE_FIELD}").iter_errors(undone[ev.CAUSE_FIELD])]
    assert set(EXAMPLES["knock"]) == {"reason"}


def test_the_power_levels_differ_as_the_document_says() -> None:
    said = {what: how for what, how in rows("4.5 权限等级", "| 频道或情形 | 哪里不一样 |")}
    plain = EXAMPLES["power levels chat"]
    for what in ("群公告", "群文件", "全员禁言"):
        assert re.findall(r"`events_default` (?:都)?是 (\d+)$", said.pop(what)) == ["50"]
    raised = {**plain, "events_default": 50}

    _, channels = written(example_community())
    assert channels["announcement"][(plan.PL, "")] == raised
    assert channels["files"][(plan.PL, "")] == plain
    settings = ev.parse_settings({**SETTINGS.content(), "file_uploaders": "admins"})
    _, channels = written(example_community(settings=settings))
    assert channels["files"][(plan.PL, "")] == raised
    _, channels = written(example_community(mute_all=ev.MuteAll(True)))
    assert all(channel[(plan.PL, "")] == raised for channel in channels.values())

    frozen, ended = said.values()
    [closed] = re.findall(r"；([^；]+) 都是 100；", frozen)
    *names, outer, inner = quoted(closed)
    levels = {name: 100 for name in names} | {outer: {inner: 100}}
    left = {name: int(level) for name, level in re.findall(r"`([a-z.]+)` (\d+)", frozen)}
    everywhere = {"m.room.tombstone": left.pop("m.room.tombstone")}
    space, channels = written(example_community(frozen=ev.Frozen(2)))
    for found, users, extra in (
        (space, EXAMPLES["power levels space"]["users"], ev.DISSOLVED),
        (channels["chat"], plain["users"], plan.REDACTION),
    ):
        assert found[(plan.PL, "")] == {
            **levels,
            "users": users,
            "users_default": 0,
            "events": {**everywhere, extra: left.pop(extra)},
        }
    assert not left
    [closed] = re.findall(r"，(`events_default`.+) 都是 100", ended)
    nobody: dict[str, Any] = {"users": {}, "users_default": 0, "events": {}}
    assert nobody | {name: 100 for name in quoted(closed)} == plan.SILENCE


# ---------------------------------------------------------------------------
# The words


def test_a_new_community_has_the_state_that_the_document_lists() -> None:
    server = start_server()
    space_id = server.create_community(
        "ann",
        join_mode="approval",
        description="每周六下午。",
        avatar=f"mxc://{SERVER}/avatar",
        retention_days=30,
    )
    space = server.api.room(space_id)
    found = {kind for kind, _ in space.state} - {MEMBER, ev.STATUS, plan.SPACE_CHILD}
    of_space = [words for words, _ in rows("3.2 空间", "| 事件 | 内容 |")]
    assert found == {word for words in of_space for word in quoted(words)}

    of_channel = {word for word, _ in rows("3.3 频道", "| 事件 | 内容 |") for word in quoted(word)}
    for key, room_id in space.content(ev.STATUS)["channels"].items():  # type: ignore[index]
        found = {kind for kind, _ in server.api.room(room_id).state} - {MEMBER}
        assert found == of_channel - ({ev.RETENTION} if key != "general" else set())


def test_the_words_are_all_there_are() -> None:
    writers: dict[str, set[str]] = {}
    for kind, writer, _ in rows("4.1 事件", "| 事件 | 谁写 | 内容 |"):
        writers.setdefault(writer, set()).update(quoted(kind))
    assert writers == {
        "群主": ev.OWNER_TYPES,
        "群主、管理员": ev.ADMIN_TYPES,
        "服务账号": ev.SERVICE_TYPES | {ev.STATUS},
    }
    operations = rows(
        "6. 每件事怎样做，随后发生什么", "| 要做的事 | 谁能做 | 在空间里写什么 | 随后 |"
    )
    done = {(who, word) for _, who, what, _ in operations for word in quoted(what)}
    assert {(who, kind) for who in ("群主", "群主、管理员") for kind in writers[who]} <= done

    header = "| `kind` | 是什么 | 谁能发言 | 消息留多久 | 一个社群里有几个 |"
    assert [quoted(kind) for kind, *_ in rows("3.3 频道", header)] == [
        [kind] for kind in ev.CHANNEL_KINDS
    ]
    header = "| `join_mode` | 空间的 `join_rule` | 频道 | 怎样进来 |"
    assert [
        (*quoted(mode), *quoted(rule), channels == "端到端加密")
        for mode, rule, channels, _ in rows("5.1 三种加入方式", header)
    ] == [
        (mode, rule, mode in ev.ENCRYPTED_JOIN_MODES)
        for mode, rule in plan.SPACE_JOIN_RULES.items()
    ]
    fields = [quoted(field) for field, _ in rows("4.4 结果：`status`", "| 字段 | 内容 |")]
    assert fields == [[field] for field in EXAMPLES[ev.STATUS] if field != "v"]
    [outcomes] = re.findall(r"^`outcome` 是 (.+?)。", DOCUMENT, re.MULTILINE)
    assert quoted(outcomes) == [*ev.APPLICATION_OUTCOMES]
    [kinds] = [
        operation["requestBody"]["content"]["application/json"]["schema"]["properties"]["kind"]
        for item in HTTP[CLIENT]["paths"].values()
        for operation in item.values()
        if operation["operationId"] == "declareMedia"
    ]
    of_communities = {quoted(kind)[0] for kind, *_ in rows("9. 文件", FILE_KINDS)}
    assert of_communities == {*kinds["enum"]} - {"dm", "profile"}


def test_the_reasons_and_errors_are_all_there_are() -> None:
    checks = rows("4.2 收什么，不收什么", "| 检查 | `reason` |")
    checks += rows("4.2 收什么，不收什么", "| 事件 | 规则 | `reason` |")
    assert {word for *_, reason in checks for word in quoted(reason)} == {*Reason}
    answered = {
        reason: quoted(answer)[0]
        for reasons, answer in rows("4.3 查两遍", "| `reason` | `errcode` |")
        for reason in quoted(reasons)
    }
    assert answered == {reason: Rejection(reason, "").error("").errcode for reason in Reason}
    assert {*re.findall(r"USIR_[A-Z_]+", DOCUMENT)} <= {*vars(error_codes)}

    errors = yaml.safe_load((CONTRACTS / "errors/community.yaml").read_text(encoding="utf-8"))
    [limits] = [e["doc"] for e in errors["errors"] if e["code"].endswith("_LIMIT_EXCEEDED")]
    said = {word for *_, limit in rows("12. 限制", LIMITS) for word in quoted(limit)}
    assert said == {*re.findall(r"[a-z_]+", limits)} - {"limit", "max"}


FILE_KINDS = "| `kind` | 是什么 | 什么时候没有 |"
LIMITS = "| 限制 | 默认 | 谁定 | 超过时 `limit` 是 |"


# ---------------------------------------------------------------------------
# The numbers


def often(limit: Limit) -> str:
    return f"每秒 {limit.per_second:g} 次，最多攒 {limit.burst} 次"


def default(key: str) -> Any:
    return TUNABLES[key].default


SECOND, MINUTE, HOUR, DAY = 1000, 60_000, 3_600_000, 86_400_000
ENDED = ENDED_CHANNEL_MS // MINUTE
KEPT_DAYS = "{} 到 {}".format(
    default("community.retention_min_days"), default("community.retention_max_days")
)


@pytest.mark.parametrize(
    "said",
    [
        # Section 3: the order of a channel in the space.
        f"写成 {len(plan.child_order(0))} 位，前面补零",
        # Section 4: the limits of the settings, and what the status holds.
        f"范围里，默认是 {KEPT_DAYS} |",
        f"上限，默认 {default('community.max_channels')} 个 |",
        f"上限，默认 {default('community.max_muted')} 个。",
        f"新的在前，最多 {reconciler.STATUS_REJECTED} 个。",
        f"等得久的在前，最多 {reconciler.STATUS_PENDING} 个 |",
        # Section 5: asking for a preview, and applying.
        f"问的一方最多等 {preview.FETCH_TIMEOUT_MS // SECOND} 秒，"
        f"最多读 {answers.SmallObject.MAX_RESPONSE_SIZE // 1024} KiB",
        f"写的理由，最多 {ev.MAX_REASON} 个字符",
        f"最多等 {withdrawals.TIMEOUT_S} 秒。",
        f"再补交，{withdrawals.KEPT_MS // DAY} 天以内都来得及",
        f"上的社群满 {departures.GRACE_MS // SECOND} 秒，",
        # Section 6: the number of a request to create a community.
        f"服务器至少记 {store.REQUESTS_KEPT_MS // HOUR} 小时",
        # Section 7: what is over is deleted later.
        f"4. 至少 {ENDED} 分钟以后删除频道，",
        f"5. 空间留 {default('community.dissolved_days')} 天再删，",
        f"也没有它了；至少 {ENDED} 分钟以后删除。",
        f"默认冻结 {default('governance.closure_days')} 天，运营者可以改，"
        f"最少 {TUNABLES['governance.closure_days'].minimum} 天",
        # Section 8: how long messages and copies stay.
        f"允许的最长天数，默认 {default('community.retention_max_days')}。"
        f"频道还没有写时按 {default('community.retention_default_days')} 天",
        f"超过 {default('retention.other_days')} 天的消息都删",
        f"每个频道，至少 {DISSOLVED_CHANNELS_MS // MINUTE} 分钟以后；"
        f"空间，{default('community.dissolved_days')} 天以后",
        f"这个频道，{DISSOLVED_CHANNELS_MS // MINUTE} 分钟以后还是这样才删",
        # Section 9: files that nobody sent.
        f"{default('media.claim_ttl_s') * SECOND // HOUR} 小时里没有这一步的",
        # Section 12: the limits.
        f"不算服务账号 | {default('community.max_members')} | ",
        f"频道数 | {default('community.max_channels')} | ",
        f"被禁言的人 | {default('community.max_muted')} | ",
        f"留几天 | {KEPT_DAYS}，新社群 {default('community.retention_default_days')} | ",
        f"在几个社群里 | {default('community.max_joined')} | ",
        f"几个社群的群主 | {default('community.max_owned')} | ",
        f"最多占 {LEVELS_BYTES // 1000} 000 字节，"
        f"每个人占用户 ID 的长度再加 {_listed_bytes('')} 个字节。"
        f"用户 ID 有 30 个字符时放得下 {LEVELS_BYTES // _listed_bytes('@' * 30) // 100}00 多人，"
        f"60 个字符时放得下 {LEVELS_BYTES // _listed_bytes('@' * 60) // 100}00 多人",
        f"一个文件 | {default('media.max_file_bytes') // MB} MB | ",
        f"全部文件 | {default('media.community_bytes') // GB} GB | ",
        f"在一个社群里 | {default('media.member_bytes') // MB} MB | ",
        f"一个账号的全部文件 | {default('media.account_bytes') // GB} GB | ",
        f"`join_info` 每个来源地址{often(preview.JOIN_INFO_LIMIT)}；"
        f"App 问自己的服务器要预览，每个账号{often(preview.PREVIEW_LIMIT)}",
    ],
)
def test_the_document_has_the_numbers_of_the_code(said: str) -> None:
    assert said in DOCUMENT


def test_what_the_document_says_of_all_servers_is_so_for_all() -> None:
    """ "一天" of section 8, and the times that a community's server and the others share."""
    assert default("retention.day_ms") == DAY
    assert ENDED_CHANNEL_MS == DISSOLVED_CHANNELS_MS
    assert existence.FETCH_TIMEOUT_MS == preview.FETCH_TIMEOUT_MS
