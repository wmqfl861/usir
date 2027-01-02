# SPDX-License-Identifier: AGPL-3.0-only
"""The operator's announcements (R01-09): the admin API of admin-governance.yaml and
``server_info.announcements`` of client-auth.yaml (WP1)."""

from __future__ import annotations

import json
import logging
from pathlib import Path
from typing import Any
from urllib.parse import quote

import pytest
import yaml
from jsonschema import Draft202012Validator
from referencing import Registry, Resource
from referencing.jsonschema import DRAFT202012
from synapse.api.errors import SynapseError
from twisted.internet import defer

from usir_synapse import UsirModule
from usir_synapse.common import constants
from usir_synapse.common.router import ADMIN_SESSION_COOKIE, AdminSession, Group
from usir_synapse.common.testing import (
    FakeAdminApi,
    FakeModuleApi,
    FakeRequest,
    resolve,
    started,
)
from usir_synapse.governance import ANNOUNCEMENTS_TASK, Governance
from usir_synapse.governance.announcements import (
    AGAIN_MS,
    BODY_MAX,
    MAX_BYTES,
    MAX_COUNT,
    REQUEST_MAX_BYTES,
    TITLE_MAX,
    Announcement,
    Announcements,
    AnnouncementsFull,
    size_of,
)

COOKIE = "session-of-ak"
CONTRACTS = Path(__file__).resolve().parents[4] / "contracts"
BASE = "https://contracts.invalid/"
ADMIN_SPEC: dict[str, Any] = yaml.safe_load(
    (CONTRACTS / "http" / "admin-governance.yaml").read_text()
)
AUTH_SPEC: dict[str, Any] = yaml.safe_load((CONTRACTS / "http" / "client-auth.yaml").read_text())
SHUTDOWN = "本服务器将于 2027 年 3 月 1 日停止服务，请在此之前导出聊天记录。"


def registry() -> Registry:
    """The contract files, so that their references resolve."""
    found: Registry = Registry()
    for path in sorted((CONTRACTS / "http").glob("*.yaml")):
        found = found.with_resource(
            BASE + "http/" + path.name,
            Resource.from_contents(
                yaml.safe_load(path.read_text()), default_specification=DRAFT202012
            ),
        )
    defs = json.loads((CONTRACTS / "events" / "defs.schema.json").read_text())
    return found.with_resource(
        BASE + "events/defs.schema.json",
        Resource.from_contents(defs, default_specification=DRAFT202012),
    )


REGISTRY = registry()


def validator(file: str, *pointer: str) -> Draft202012Validator:
    """The schema at ``pointer`` in a contract file, its references resolved."""
    escaped = "/".join(part.replace("~", "~0").replace("/", "~1") for part in pointer)
    return Draft202012Validator({"$ref": f"{BASE}http/{file}#/{escaped}"}, registry=REGISTRY)


def operation_of(operation_id: str) -> tuple[str, str, dict[str, Any]]:
    for path, item in ADMIN_SPEC["paths"].items():
        for method, operation in item.items():
            if isinstance(operation, dict) and operation.get("operationId") == operation_id:
                return path, method, operation
    raise KeyError(operation_id)


def answer_of(operation_id: str) -> Draft202012Validator:
    """The 200 answer of an operation of admin-governance.yaml."""
    path, method, operation = operation_of(operation_id)
    response = operation["responses"]["200"]
    where = ("paths", path, method, "responses", "200")
    if "$ref" in response:
        where = ("components", "responses", response["$ref"].rsplit("/", 1)[1])
    return validator("admin-governance.yaml", *where, "content", "application/json", "schema")


def request_of(operation_id: str) -> Draft202012Validator:
    """The request body of an operation of admin-governance.yaml."""
    path, method, operation = operation_of(operation_id)
    body = operation["requestBody"]
    where = ("paths", path, method, "requestBody")
    if "$ref" in body:
        where = ("components", "requestBodies", body["$ref"].rsplit("/", 1)[1])
    return validator("admin-governance.yaml", *where, "content", "application/json", "schema")


#: server_info.announcements as client-auth.yaml (WP1) gives it.
SERVER_INFO = validator(
    "client-auth.yaml", "components", "schemas", "ServerInfo", "properties", "announcements"
)
LISTED = answer_of("listAnnouncements")
PUBLISHED = answer_of("publishAnnouncement")
UPDATED = answer_of("updateAnnouncement")
DELETED = answer_of("deleteAnnouncement")
PUBLISH_BODY = request_of("publishAnnouncement")


class Sessions:
    async def verify(self, token: str) -> AdminSession | None:
        if token == COOKIE:
            return AdminSession(session_id="s1", actor="ak", expires_ts=2**50)
        return None


class Admin:
    def __init__(self) -> None:
        self.api = FakeModuleApi()
        self.module = UsirModule(  # type: ignore[arg-type]
            UsirModule.parse_config({"subpackages": ["governance"]}),
            self.api,
            http=FakeAdminApi(self.api),
        )
        self.module.ctx.router.install_admin_sessions(Sessions(), owner="test")
        assert resolve(self.module.started)

    @property
    def governance(self) -> Governance:
        part = self.module.part("governance")
        assert isinstance(part, Governance)
        return part

    def call(
        self, method: str, path: str, body: Any = None, *, cookie: str | None = COOKIE
    ) -> tuple[int, dict[str, Any]]:
        request = FakeRequest(
            method,
            constants.HTTP_ADMIN_V1 + path,
            json_body=body,
            headers={"Content-Type": "application/json"},
            cookies={ADMIN_SESSION_COOKIE: cookie} if cookie is not None else None,
        )
        try:
            return resolve(self.module.ctx.router.dispatch(Group.ADMIN, request))  # type: ignore[arg-type]
        except SynapseError as e:
            return e.code, {"errcode": e.errcode}

    def publish(self, body: str = SHUTDOWN, **fields: Any) -> tuple[int, dict[str, Any]]:
        sent = {"v": 1, "body": body, **fields}
        PUBLISH_BODY.validate(sent)
        return self.call("POST", "/announcements", sent)

    def published_id(self, body: str = SHUTDOWN, **fields: Any) -> str:
        status, answer = self.publish(body, **fields)
        assert status == 200, answer
        return str(answer["announcement"]["id"])

    def update(self, announcement_id: str, body: Any) -> tuple[int, dict[str, Any]]:
        return self.call("PUT", "/announcements/" + quote(announcement_id, safe=""), body)

    def delete(self, announcement_id: str) -> tuple[int, dict[str, Any]]:
        return self.call("DELETE", "/announcements/" + quote(announcement_id, safe=""))

    def listed(self) -> list[dict[str, Any]]:
        status, answer = self.call("GET", "/announcements")
        assert status == 200, answer
        LISTED.validate(answer)
        return list(answer["items"])

    def server_info(self) -> list[dict[str, Any]]:
        request = FakeRequest("GET", constants.HTTP_CLIENT_V1 + "/server_info")
        status, info = resolve(self.module.ctx.router.dispatch(Group.CLIENT, request))  # type: ignore[arg-type]
        assert status == 200
        SERVER_INFO.validate(info["announcements"])
        return list(info["announcements"])

    def actions(self) -> list[tuple[str, str, str, str | None]]:
        rows = resolve(self.governance.log.recent())
        return [(a.actor, a.action, a.target, a.note) for a in reversed(rows)]


@pytest.fixture
def admin() -> Admin:
    return Admin()


# ---- Publishing, changing, taking down ------------------------------------------------------


def test_nothing_is_announced_at_first(admin: Admin) -> None:
    assert admin.server_info() == []
    assert admin.listed() == []


def test_an_announcement_is_in_server_info_at_once_and_logged(admin: Admin) -> None:
    status, answer = admin.publish(title="停止服务的通知", lang="zh-Hans")
    assert status == 200, answer
    PUBLISHED.validate(answer)
    made = answer["announcement"]
    assert len(made["id"]) == 22
    assert made == {
        "id": made["id"],
        "ts": admin.api.clock.now_ms,
        "title": "停止服务的通知",
        "body": SHUTDOWN,
        "lang": "zh-Hans",
    }
    assert admin.server_info() == [made]
    assert admin.listed() == [made]
    assert admin.actions() == [("ak", "announcement.publish", made["id"], None)]


def test_title_and_lang_may_be_left_out(admin: Admin) -> None:
    status, answer = admin.publish("明天凌晨维护一小时。")
    assert status == 200, answer
    assert set(answer["announcement"]) == {"id", "ts", "body"}
    assert admin.server_info() == [answer["announcement"]]


def test_every_announcement_gets_an_id_of_its_own(admin: Admin) -> None:
    fields = {"title": "停止服务的通知", "lang": "zh-Hans"}
    ids = [admin.published_id(**fields), admin.published_id("明天凌晨维护一小时。", **fields)]
    for name, other in (("title", "通知"), ("lang", "zh-Hant")):
        ids.append(admin.published_id(**(fields | {name: other})))
        ids.append(admin.published_id(**{k: v for k, v in fields.items() if k != name}))
    assert len(set(ids)) == len(ids) == len(admin.server_info())


def test_sent_again_when_the_answer_got_lost_it_is_published_once(admin: Admin) -> None:
    for n in range(MAX_COUNT - 1):
        admin.published_id(f"第 {n} 条")
    _, answer = admin.publish(title="停止服务的通知", lang="zh-Hans")
    before = admin.server_info(), admin.actions()
    for ms in (0, AGAIN_MS - 1):
        admin.api.clock.advance(ms)
        assert admin.publish(title="停止服务的通知", lang="zh-Hans") == (200, answer)
    assert (admin.server_info(), admin.actions()) == before


def test_the_same_words_later_are_another_announcement(admin: Admin) -> None:
    first = admin.published_id()
    admin.api.clock.advance(AGAIN_MS)
    second = admin.published_id()
    assert [a["id"] for a in admin.server_info()] == [second, first]


def test_the_list_is_newest_first(admin: Admin) -> None:
    ids = []
    for n in range(3):
        ids.append(admin.published_id(f"第 {n} 条"))
        admin.api.advance(1000)
    assert [a["id"] for a in admin.listed()] == list(reversed(ids))
    assert [a["id"] for a in admin.server_info()] == list(reversed(ids))


def test_announcements_of_the_same_millisecond_keep_one_order(admin: Admin) -> None:
    ids = [admin.published_id(f"第 {n} 条") for n in range(4)]
    assert [a["id"] for a in admin.listed()] == sorted(ids)
    assert [a["id"] for a in admin.server_info()] == sorted(ids)


def test_a_change_replaces_the_announcement_and_its_ts(admin: Admin) -> None:
    announcement_id = admin.published_id(title="旧标题", lang="zh")
    published_ts = admin.api.clock.now_ms
    admin.api.advance(60_000)
    status, answer = admin.update(announcement_id, {"v": 1, "body": "改过的内容"})
    assert status == 200, answer
    UPDATED.validate(answer)
    changed = {"id": announcement_id, "ts": published_ts + 60_000, "body": "改过的内容"}
    assert answer["announcement"] == changed
    # An app that compares id and ts sees it as new; the title and lang are gone.
    assert admin.server_info() == [changed]
    assert admin.listed() == [changed]
    assert [a[1:] for a in admin.actions()] == [
        ("announcement.publish", announcement_id, None),
        ("announcement.update", announcement_id, None),
    ]


def test_a_changed_announcement_moves_to_the_top(admin: Admin) -> None:
    older = admin.published_id("旧的")
    admin.api.advance(1000)
    newer = admin.published_id("新的")
    admin.api.advance(1000)
    assert admin.update(older, {"v": 1, "body": "旧的，改过"})[0] == 200
    assert [a["id"] for a in admin.server_info()] == [older, newer]


def test_taking_one_down_takes_it_out_of_server_info_at_once(admin: Admin) -> None:
    keep = admin.published_id("留着")
    gone = admin.published_id("撤下")
    status, answer = admin.delete(gone)
    assert (status, answer) == (200, {"v": 1})
    DELETED.validate(answer)
    assert [a["id"] for a in admin.server_info()] == [keep]
    assert [a[1:] for a in admin.actions()][-1] == ("announcement.delete", gone, None)


def test_unknown_announcements_answer_404(admin: Admin) -> None:
    unknown = "A" * 22
    for status, answer in (admin.update(unknown, {"v": 1, "body": "x"}), admin.delete(unknown)):
        assert (status, answer["errcode"]) == (404, "M_NOT_FOUND")
    gone = admin.published_id()
    assert admin.delete(gone)[0] == 200
    assert admin.delete(gone)[1]["errcode"] == "M_NOT_FOUND"
    assert admin.update(gone, {"v": 1, "body": "x"})[1]["errcode"] == "M_NOT_FOUND"
    assert admin.server_info() == []
    assert [a[1] for a in admin.actions()] == ["announcement.publish", "announcement.delete"]


@pytest.mark.parametrize(
    "announcement_id", ["short", "A" * 21, "A" * 23, "A" * 21 + "=", "A" * 21 + "."]
)
def test_malformed_ids_are_refused(admin: Admin, announcement_id: str) -> None:
    for status, answer in (
        admin.update(announcement_id, {"v": 1, "body": "x"}),
        admin.delete(announcement_id),
    ):
        assert (status, answer["errcode"]) == (400, "M_INVALID_PARAM")
    assert admin.actions() == []


# ---- What is refused ----------------------------------------------------------------------


@pytest.mark.parametrize(
    ("body", "errcode"),
    [
        ({"body": "x"}, "M_MISSING_PARAM"),
        ({"v": 2, "body": "x"}, "M_INVALID_PARAM"),
        ({"v": True, "body": "x"}, "M_INVALID_PARAM"),
        ({"v": 1}, "M_MISSING_PARAM"),
        ({"v": 1, "body": None}, "M_MISSING_PARAM"),
        ({"v": 1, "body": ""}, "M_INVALID_PARAM"),
        ({"v": 1, "body": " \n\t　"}, "M_INVALID_PARAM"),
        ({"v": 1, "body": 5}, "M_INVALID_PARAM"),
        ({"v": 1, "body": ["x"]}, "M_INVALID_PARAM"),
        ({"v": 1, "body": "x" * (BODY_MAX + 1)}, "M_INVALID_PARAM"),
        ({"v": 1, "body": "x\x00"}, "M_INVALID_PARAM"),
        ({"v": 1, "body": "x", "title": ""}, "M_INVALID_PARAM"),
        ({"v": 1, "body": "x", "title": "  "}, "M_INVALID_PARAM"),
        ({"v": 1, "body": "x", "title": 1}, "M_INVALID_PARAM"),
        ({"v": 1, "body": "x", "title": "x" * (TITLE_MAX + 1)}, "M_INVALID_PARAM"),
        ({"v": 1, "body": "x", "title": "\x00"}, "M_INVALID_PARAM"),
        ({"v": 1, "body": "x", "lang": "zh_CN"}, "M_INVALID_PARAM"),
        ({"v": 1, "body": "x", "lang": "chinese"}, "M_INVALID_PARAM"),
        ({"v": 1, "body": "x", "lang": "zh-"}, "M_INVALID_PARAM"),
        ({"v": 1, "body": "x", "lang": "zh-Hans" + "-abcdefgh" * 4}, "M_INVALID_PARAM"),
        ({"v": 1, "body": "x", "lang": ""}, "M_INVALID_PARAM"),
        ({"v": 1, "body": "x", "lang": 7}, "M_INVALID_PARAM"),
    ],
)
def test_bad_bodies_are_refused(admin: Admin, body: dict[str, Any], errcode: str) -> None:
    status, answer = admin.call("POST", "/announcements", body)
    assert (status, answer["errcode"]) == (400, errcode)
    announcement_id = admin.published_id()
    status, answer = admin.update(announcement_id, body)
    assert (status, answer["errcode"]) == (400, errcode)
    assert [a["body"] for a in admin.server_info()] == [SHUTDOWN]
    assert [a[1] for a in admin.actions()] == ["announcement.publish"]


def test_the_contract_refuses_the_same_bodies() -> None:
    for refused in (
        {"v": 1},
        {"v": 1, "body": ""},
        {"v": 1, "body": "x" * (BODY_MAX + 1)},
        {"v": 1, "body": "x", "title": "x" * (TITLE_MAX + 1)},
        {"v": 1, "body": "x\x00"},
        {"v": 1, "body": "x", "title": "\x00"},
        {"v": 1, "body": "x", "lang": "zh_CN"},
    ):
        assert not PUBLISH_BODY.is_valid(refused)


def test_a_body_that_is_not_json_is_refused(admin: Admin) -> None:
    request = FakeRequest(
        "POST",
        constants.HTTP_ADMIN_V1 + "/announcements",
        body=b"{not json",
        headers={"Content-Type": "application/json"},
        cookies={ADMIN_SESSION_COOKIE: COOKIE},
    )
    with pytest.raises(SynapseError) as refused:
        resolve(admin.module.ctx.router.dispatch(Group.ADMIN, request))  # type: ignore[arg-type]
    assert refused.value.errcode == "M_NOT_JSON"


def test_a_lone_surrogate_is_refused_not_stored(admin: Admin) -> None:
    raw = b'{"v": 1, "body": "\\ud800"}'
    request = FakeRequest(
        "POST",
        constants.HTTP_ADMIN_V1 + "/announcements",
        body=raw,
        headers={"Content-Type": "application/json"},
        cookies={ADMIN_SESSION_COOKIE: COOKIE},
    )
    with pytest.raises(SynapseError) as refused:
        resolve(admin.module.ctx.router.dispatch(Group.ADMIN, request))  # type: ignore[arg-type]
    assert (refused.value.code, refused.value.errcode) == (400, "M_INVALID_PARAM")
    assert admin.server_info() == []


def test_lengths_count_characters_not_bytes(admin: Admin) -> None:
    # 10 000 characters of three bytes each, and a title of 200 four-byte emoji.
    status, answer = admin.publish("停" * BODY_MAX, title="📢" * TITLE_MAX)
    assert status == 200, answer
    assert len(admin.server_info()[0]["body"]) == BODY_MAX


def raw_publish(admin: Admin, raw: bytes) -> tuple[int, str]:
    request = FakeRequest(
        "POST",
        constants.HTTP_ADMIN_V1 + "/announcements",
        body=raw,
        headers={"Content-Type": "application/json"},
        cookies={ADMIN_SESSION_COOKIE: COOKIE},
    )
    try:
        status, _ = resolve(admin.module.ctx.router.dispatch(Group.ADMIN, request))  # type: ignore[arg-type]
    except SynapseError as e:
        return e.code, e.errcode
    return status, ""


def test_every_character_may_be_sent_as_an_escape(admin: Admin) -> None:
    # 12 bytes for each emoji written as two \u escapes: 120 000 bytes for the body.
    sent = {"v": 1, "title": "📢" * TITLE_MAX, "body": "📢" * BODY_MAX}
    raw = json.dumps(sent).encode()
    assert 65_536 < len(raw) <= REQUEST_MAX_BYTES
    assert raw_publish(admin, raw) == (200, "")
    (shown,) = admin.server_info()
    assert (shown["title"], shown["body"]) == (sent["title"], sent["body"])


def test_a_request_body_past_its_limit_is_refused(admin: Admin) -> None:
    raw = json.dumps({"v": 1, "body": "x", "padding": "x" * REQUEST_MAX_BYTES}).encode()
    assert raw_publish(admin, raw) == (413, "M_TOO_LARGE")
    assert admin.server_info() == []


def test_text_is_kept_as_it_was_sent(admin: Admin) -> None:
    body = "  第一行\n\n第二行，<b>不是网页</b>  \n"
    admin.published_id(body, title=" 标题 ")
    (shown,) = admin.server_info()
    assert (shown["title"], shown["body"]) == (" 标题 ", body)


# ---- Limits --------------------------------------------------------------------------------


def test_at_most_ten_announcements(admin: Admin) -> None:
    for n in range(MAX_COUNT):
        admin.published_id(f"第 {n} 条")
    status, answer = admin.publish("第 11 条")
    assert (status, answer["errcode"]) == (413, "M_TOO_LARGE")
    assert len(admin.server_info()) == MAX_COUNT == len(admin.listed())
    assert [a[1] for a in admin.actions()].count("announcement.publish") == MAX_COUNT
    # Taking one down makes room again.
    assert admin.delete(admin.listed()[-1]["id"])[0] == 200
    assert admin.publish("第 11 条")[0] == 200


def test_at_most_64_kib_together(admin: Admin) -> None:
    # Two of 30 000 bytes and one of 3 000 fit; one more does not, nor does growing
    # the small one to 6 000 bytes.
    big = [admin.published_id(c * BODY_MAX) for c in "停止"]
    small = admin.published_id("服" * 1000)
    status, answer = admin.publish("务" * 1000)
    assert (status, answer["errcode"]) == (413, "M_TOO_LARGE")
    status, answer = admin.update(small, {"v": 1, "body": "服" * 2000})
    assert (status, answer["errcode"]) == (413, "M_TOO_LARGE")
    shown = admin.server_info()
    assert {a["id"] for a in shown} == {*big, small}
    assert len(json.dumps(shown, ensure_ascii=False, separators=(",", ":")).encode()) <= MAX_BYTES
    assert [a["body"] for a in shown if a["id"] == small] == ["服" * 1000]
    assert [a[1] for a in admin.actions()] == ["announcement.publish"] * 3
    # A change that keeps the list small enough goes through.
    assert admin.update(small, {"v": 1, "body": "服" * 1500})[0] == 200
    assert admin.delete(big[0])[0] == 200
    assert admin.publish("务" * 1000)[0] == 200


def test_the_size_is_counted_as_compact_json_in_utf8() -> None:
    items = [
        Announcement(f"{n:022d}", n, "停" * BODY_MAX, "务" * TITLE_MAX, "zh-Hans") for n in range(2)
    ]
    entries = [a.as_json() for a in sorted(items, key=lambda a: -a.ts)]
    carried = json.dumps(entries, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
    assert size_of(items) == len(carried) <= MAX_BYTES


# ---- Who may, and what is written down -----------------------------------------------------


@pytest.mark.parametrize(
    ("method", "path"),
    [
        ("GET", "/announcements"),
        ("POST", "/announcements"),
        ("PUT", "/announcements/" + "A" * 22),
        ("DELETE", "/announcements/" + "A" * 22),
    ],
)
def test_the_announcements_need_an_admin_session(admin: Admin, method: str, path: str) -> None:
    body = {"v": 1, "body": "x"} if method in ("POST", "PUT") else None
    status, answer = admin.call(method, path, body, cookie=None)
    assert (status, answer["errcode"]) == (401, "USIR_ADMIN_SESSION_REQUIRED")
    status, answer = admin.call(method, path, body, cookie="someone-else")
    assert (status, answer["errcode"]) == (401, "USIR_ADMIN_SESSION_INVALID")
    assert admin.server_info() == [] and admin.actions() == []


def test_titles_and_bodies_go_to_no_log(admin: Admin, caplog: pytest.LogCaptureFixture) -> None:
    caplog.set_level(logging.DEBUG)
    announcement_id = admin.published_id("机密的正文", title="机密的标题")
    admin.update(announcement_id, {"v": 1, "body": "改过的机密正文", "title": "改过的标题"})
    admin.call("POST", "/announcements", {"v": 1, "body": "x", "title": "超长的标题" * 50})
    admin.delete(announcement_id)
    logged = "\n".join(r.getMessage() for r in caplog.records)
    assert announcement_id in logged
    for secret in ("机密", "改过的", "超长的标题"):
        assert secret not in logged
    assert all(note is None for *_, note in admin.actions())


def test_error_messages_do_not_repeat_what_was_sent(admin: Admin) -> None:
    for body in (
        {"v": 1, "body": "x", "lang": "秘密语言"},
        {"v": 1, "body": "x", "title": "秘" * 201},
    ):
        request = FakeRequest(
            "POST",
            constants.HTTP_ADMIN_V1 + "/announcements",
            json_body=body,
            headers={"Content-Type": "application/json"},
            cookies={ADMIN_SESSION_COOKIE: COOKIE},
        )
        with pytest.raises(SynapseError) as refused:
            resolve(admin.module.ctx.router.dispatch(Group.ADMIN, request))  # type: ignore[arg-type]
        assert "秘" not in refused.value.msg


# ---- Memory and the database ---------------------------------------------------------------


def test_server_info_hands_out_copies(admin: Admin) -> None:
    admin.published_id(title="标题")
    admin.server_info()[0]["body"] = "被改了"
    admin.governance.announcements.published()[0]["title"] = "被改了"
    (shown,) = admin.server_info()
    assert (shown["title"], shown["body"]) == ("标题", SHUTDOWN)


def test_server_info_reads_memory_not_the_database(admin: Admin) -> None:
    admin.published_id()
    before = len(admin.api.db.interactions)
    for _ in range(5):
        admin.server_info()
    assert admin.api.db.interactions[before:] == []


def test_the_announcements_are_read_back_after_a_restart(admin: Admin) -> None:
    announcement_id = admin.published_id(title="标题", lang="zh")
    again = Announcements(admin.api)
    assert again.published() == []
    resolve(again.load())
    assert again.published() == admin.server_info()
    assert again.published()[0]["id"] == announcement_id


def test_the_list_is_read_again_from_the_database_every_minute(admin: Admin) -> None:
    other = Announcements(admin.api)
    made = resolve(other.publish("另一个进程发的", None, None, admin.api.clock.now_ms))
    assert admin.server_info() == []
    admin.api.run_looping_call("usir_" + ANNOUNCEMENTS_TASK)
    assert admin.server_info() == [made.as_json()]


LIST = "usir_governance_announcements_list"
PUBLISH = "usir_governance_announcements_publish"


class SlowDb:
    """Holds the next interaction named ``late`` (run at once, answered when released)
    or ``waiting`` (run only when released)."""

    def __init__(self, api: FakeModuleApi) -> None:
        self._api = api
        self.late: str | None = None
        self.waiting: str | None = None
        self.held: list[defer.Deferred[None]] = []
        self.ran: list[str] = []

    async def _hold(self) -> None:
        wait: defer.Deferred[None] = defer.Deferred()
        self.held.append(wait)
        await wait

    async def run_db_interaction(self, desc: str, func: Any, *args: Any) -> Any:
        if desc == self.waiting:
            self.waiting = None
            await self._hold()
        result = self._api.db.run(desc, func, *args)
        self.ran.append(desc)
        if desc == self.late:
            self.late = None
            await self._hold()
        return result


def test_a_load_that_began_before_a_change_does_not_undo_it(admin: Admin) -> None:
    db = SlowDb(admin.api)
    store = Announcements(db)  # type: ignore[arg-type]
    db.late = LIST
    stale = started(store.load())  # reads the empty list, its answer comes late
    assert not stale.called
    made = resolve(store.publish(SHUTDOWN, None, None, admin.api.clock.now_ms))
    assert store.published() == [made.as_json()]
    db.held.pop().callback(None)
    assert stale.called
    assert store.published() == [made.as_json()]


def test_changes_run_one_at_a_time(admin: Admin) -> None:
    # So that two announcements published together cannot both fit by the limits that
    # each read before the other was written.
    db = SlowDb(admin.api)
    store = Announcements(db)  # type: ignore[arg-type]
    db.waiting = PUBLISH
    first = started(store.publish("一", None, None, 1))
    second = started(store.publish("二", None, None, 2))
    assert not first.called and not second.called
    assert db.ran == []  # the second waits for the first, not for the database
    db.held.pop().callback(None)
    assert first.called and second.called
    assert db.ran == [PUBLISH, LIST, PUBLISH, LIST]
    assert [a["body"] for a in store.published()] == ["二", "一"]


def test_a_refused_change_lets_the_next_one_run(admin: Admin) -> None:
    store = Announcements(admin.api)
    for n in range(MAX_COUNT):
        resolve(store.publish(f"第 {n} 条", None, None, n))
    with pytest.raises(AnnouncementsFull):
        resolve(store.publish("多了", None, None, 100))
    first = resolve(store.list())[0]
    assert resolve(store.delete(first.id))
    assert resolve(store.publish("又能发了", None, None, 101)).body == "又能发了"


def test_the_routes_are_the_contracts_operations(admin: Admin) -> None:
    prefix = constants.HTTP_ADMIN_V1
    operations = {
        (method.upper(), path.removeprefix(prefix))
        for path, item in ADMIN_SPEC["paths"].items()
        if path.startswith(prefix + "/announcements")
        for method in item
        if method in ("get", "put", "post", "delete", "patch")
    }
    routes = {
        (route.method, route.template)
        for route in admin.module.ctx.router.routes(Group.ADMIN)
        if route.template.startswith("/announcements")
    }
    assert (
        routes
        == operations
        == {
            ("GET", "/announcements"),
            ("POST", "/announcements"),
            ("PUT", "/announcements/{announcement_id}"),
            ("DELETE", "/announcements/{announcement_id}"),
        }
    )


def test_the_lengths_are_those_of_both_contracts() -> None:
    schemas = ADMIN_SPEC["components"]["schemas"]
    wp1 = AUTH_SPEC["components"]["schemas"]["ServerInfo"]["properties"]["announcements"]
    assert schemas["AnnouncementTitle"]["maxLength"] == TITLE_MAX
    assert schemas["AnnouncementBody"]["maxLength"] == BODY_MAX
    assert wp1["items"]["properties"]["title"]["maxLength"] == TITLE_MAX
    assert wp1["items"]["properties"]["body"]["maxLength"] == BODY_MAX
    assert wp1["items"]["required"] == ["id", "ts", "body"]
